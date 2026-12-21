//! A held slot's deposit over HTTP, Stripe faked on loopback: a calendar asks one only with
//! Stripe configured; the landing's pay link, its redirect to a Checkout Session (each POST under
//! an idempotency key), the webhook's signature, the slot booked once however often Stripe
//! delivers, the page the visitor comes back to; and a deposit paid for a slot no longer held,
//! refunded through Stripe until Stripe takes it (when a late one is, `panel`'s calendar tests).

use std::sync::{
	Arc, Mutex,
	atomic::{AtomicUsize, Ordering},
};

use axum::{
	Extension, Json, Router,
	body::{Body, to_bytes},
	extract::State,
	http::{Method, Request, StatusCode, header},
	routing::post,
};
use hmac::{KeyInit, Mac};
use jiff::{SignedDuration, Timestamp, ToSpan, tz::TimeZone};
use panel::{
	Panel,
	operator::Pii,
	testing::{Conductor, TestDb, batch, event, grant, panel},
};
use panel_core::{booking::BookingStatus, calendar::start_at, ids::LeadId};
use panel_server::{
	stripe::Stripe,
	testing::{As, Client, alias, app},
};
use sa_auth::SourceKind;
use serde_json::{Value, json};
use sha2::Sha256;
use tower::ServiceExt;

const WHSEC: &str = "whsec_test_secret";
const PAY_BASE: &str = "https://pay.example";

/// A request the fake Stripe took.
#[derive(Clone, Debug)]
struct Seen {
	path: String,
	key: Option<String>,
	auth: Option<String>,
	form: Vec<(String, String)>,
}

impl Seen {
	fn get(&self, name: &str) -> Option<&str> {
		self.form.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
	}
}

#[derive(Clone, Default)]
struct FakeStripe {
	seen: Arc<Mutex<Vec<Seen>>>,
	/// Refunds answered 500 before one succeeds.
	refunds_failing: Arc<AtomicUsize>,
}

impl FakeStripe {
	fn seen(&self, path: &str) -> Vec<Seen> {
		self.seen.lock().unwrap().iter().filter(|s| s.path == path).cloned().collect()
	}
}

async fn take(State(fake): State<FakeStripe>, req: Request<Body>) -> (StatusCode, Json<Value>) {
	let (parts, body) = req.into_parts();
	let header = |h: &str| parts.headers.get(h).map(|v| v.to_str().unwrap().to_owned());
	let body = to_bytes(body, usize::MAX).await.unwrap();
	let seen = Seen {
		path: parts.uri.path().to_owned(),
		key: header("idempotency-key"),
		auth: header("authorization"),
		form: url::form_urlencoded::parse(&body).into_owned().collect(),
	};
	fake.seen.lock().unwrap().push(seen.clone());
	match seen.path.as_str() {
		"/v1/checkout/sessions" => (
			StatusCode::OK,
			Json(json!({"id": "cs_test_1", "object": "checkout.session", "url": "https://checkout.stripe.com/c/pay/cs_test_1"})),
		),
		_ if fake.refunds_failing.load(Ordering::SeqCst) > 0 => {
			fake.refunds_failing.fetch_sub(1, Ordering::SeqCst);
			(StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": {"type": "api_error", "message": "try again"}})))
		}
		_ => (StatusCode::OK, Json(json!({"id": "re_1", "object": "refund", "status": "succeeded"}))),
	}
}

async fn fake_stripe() -> (FakeStripe, Stripe) {
	let fake = FakeStripe::default();
	let app = Router::new().route("/v1/checkout/sessions", post(take)).route("/v1/refunds", post(take)).with_state(fake.clone());
	let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
	let base = format!("http://{}", listener.local_addr().unwrap());
	tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
	let stripe = Stripe::try_new(&base, "sk_test_x", WHSEC, PAY_BASE).unwrap();
	(fake, stripe)
}

/// Stripe's `Stripe-Signature` over `body` at `t`, under `secret`.
fn signature(body: &str, t: i64, secret: &str) -> String {
	let mut mac = <hmac::Hmac<Sha256> as KeyInit>::new_from_slice(secret.as_bytes()).unwrap();
	mac.update(format!("{t}.{body}").as_bytes());
	format!("t={t},v1={}", hex::encode(mac.finalize().into_bytes()))
}

/// `checkout.session.completed` for `lead`'s session, as Stripe sends it.
fn completed(event: &str, lead: &str, payment_intent: &str) -> String {
	json!({
		"id": event,
		"object": "event",
		"type": "checkout.session.completed",
		"data": {"object": {
			"id": "cs_test_1",
			"object": "checkout.session",
			"payment_status": "paid",
			"payment_intent": payment_intent,
			"amount_total": 2000,
			"currency": "eur",
			"metadata": {"brand": "aquafix", "lead": lead},
		}},
	})
	.to_string()
}

/// One request with no assertion: its status, `Location` and body.
async fn open(app: &Router, method: Method, uri: &str, headers: &[(&str, &str)], body: &str) -> (StatusCode, Option<String>, String) {
	let mut req = Request::builder().method(method).uri(uri);
	for (k, v) in headers {
		req = req.header(*k, *v);
	}
	let res = app.clone().oneshot(req.body(Body::from(body.to_owned())).unwrap()).await.unwrap();
	let status = res.status();
	let location = res.headers().get(header::LOCATION).map(|l| l.to_str().unwrap().to_owned());
	let body = String::from_utf8(to_bytes(res.into_body(), usize::MAX).await.unwrap().to_vec()).unwrap();
	(status, location, body)
}

async fn hook(app: &Router, body: &str, signature: &str) -> (StatusCode, String) {
	let (status, _, body) = open(
		app,
		Method::POST,
		"/api/hooks/booking/stripe",
		&[("stripe-signature", signature), ("content-type", "application/json")],
		body,
	)
	.await;
	(status, body)
}

/// A deposit-asking calendar of royat, booking natively, with Ana every day 08:00–20:00; the
/// slot three days on at 10:00 in Paris.
async fn deposit_calendar(admin: &Client<'_>) -> Timestamp {
	let settings = json!({"duration_minutes": 60, "step_minutes": 30, "buffer_minutes": 0, "notice_minutes": 60, "horizon_days": 14, "prepay": {"amount_cents": 2000, "currency": "EUR"}, "routing": {"explore_bp": 0, "window_days": 90, "maturity_days": 14, "prior_assignments": 5, "currency": "EUR"}});
	let (status, made) = admin
		.post(
			"/api/v1/calendars",
			json!({"brand": "aquafix", "name": "Plumbing · Clermont", "time_zone": "Europe/Paris", "settings": settings, "places": ["royat"]}),
		)
		.await;
	assert_eq!(status, StatusCode::CREATED, "{made}");
	let (_, worker) = admin.post("/api/v1/workers", json!({"name": "Ana", "email": "ana@example.com"})).await;
	let every_day = json!([{"days": ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"], "opens": "08:00", "closes": "20:00"}]);
	let member = format!("/api/v1/calendars/{}/workers/{}", made["id"], worker["id"]);
	assert_eq!(
		admin
			.put(&member, json!({"hours": every_day, "time_off": [], "active": true, "coverage": "all", "priority_bp": 10000}))
			.await
			.0,
		StatusCode::OK
	);
	let native = json!({"settings": {"booking": {"default": "native", "providers": {}}, "phone": "+33473000000"}});
	assert_eq!(admin.put("/api/v1/places/aquafix/royat/settings", native).await.0, StatusCode::OK);
	let paris = TimeZone::get("Europe/Paris").unwrap();
	start_at(&paris, Timestamp::now().to_zoned(paris.clone()).date().checked_add(3.days()).unwrap(), "10:00").unwrap()
}

/// A lead of royat and its native request for `start`, as the landing sends them.
async fn book(panel: &Panel, lead: &str, start: Timestamp) {
	let subject = json!({"brandId": "aquafix", "locationId": "royat", "leadId": lead});
	let created = event("lead.created", Timestamp::now(), "site", subject.clone(), json!({"channel": "form"}));
	let requested = event(
		"booking.requested",
		Timestamp::now(),
		"site",
		subject,
		json!({"lead_ref": lead, "provider": "native", "start_at": start.to_string()}),
	);
	let got = panel
		.ingest(
			&grant("aquafix-site", SourceKind::Site, &["aquafix"]),
			&batch("aquafix-site", &[created, requested]),
			Timestamp::now(),
		)
		.await
		.unwrap();
	assert!(got.iter().all(|v| v.outcome == panel::Outcome::Accepted { unregistered: false }), "{got:?}");
}

async fn status_of(panel: &Panel, lead: &str) -> BookingStatus {
	let (card, _) = panel
		.lead_card(&sa_wire::ids::BrandId::parse("aquafix").unwrap(), &LeadId::parse(lead).unwrap(), Pii::Withhold, Timestamp::now())
		.await
		.unwrap()
		.unwrap();
	card.row.booking.status
}

async fn journaled(db: &TestDb, r#type: &str) -> i64 {
	sqlx::query_scalar("SELECT count(*) FROM events WHERE type = $1")
		.bind(r#type)
		.fetch_one(&db.pool().await)
		.await
		.unwrap()
}

#[tokio::test]
async fn a_calendar_asks_a_deposit_only_where_stripe_takes_it() {
	let db = TestDb::create().await;
	let conductor = Conductor::new("k1");
	let bare = app(panel(&db).await, &conductor);
	let admin = Client {
		app: &bare,
		conductor: &conductor,
		who: As::user(alias("sa:admin")),
	};
	let settings = json!({"duration_minutes": 60, "step_minutes": 30, "buffer_minutes": 0, "notice_minutes": 60, "horizon_days": 14, "prepay": {"amount_cents": 2000, "currency": "EUR"}, "routing": {"explore_bp": 0, "window_days": 90, "maturity_days": 14, "prior_assignments": 5, "currency": "EUR"}});
	let (status, body) = admin
		.post(
			"/api/v1/calendars",
			json!({"brand": "aquafix", "name": "Plumbing", "time_zone": "Europe/Paris", "settings": settings, "places": ["royat"]}),
		)
		.await;
	assert_eq!((status, body["code"].as_str()), (StatusCode::SERVICE_UNAVAILABLE, Some("payments_unavailable")), "{body}");
	assert_eq!(open(&bare, Method::POST, "/api/hooks/booking/stripe", &[], "{}").await.0, StatusCode::NOT_FOUND);
	let (status, _, body) = open(&bare, Method::GET, "/api/internal/brands/aquafix/leads/lead-1-0a1b2c3d/pay", &[], "").await;
	assert_eq!((status, body.as_str()), (StatusCode::NOT_FOUND, r#"{"error":"not_held"}"#));

	let (_, stripe) = fake_stripe().await;
	let with = bare.clone().layer(Extension(Arc::new(stripe)));
	let admin = Client { app: &with, ..admin };
	assert!(deposit_calendar(&admin).await > Timestamp::now());
}

#[tokio::test]
async fn a_held_slot_is_paid_through_checkout_and_booked_once() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	let conductor = Conductor::new("k1");
	let (fake, stripe) = fake_stripe().await;
	let app = app(panel.clone(), &conductor).layer(Extension(Arc::new(stripe)));
	let admin = Client {
		app: &app,
		conductor: &conductor,
		who: As::user(alias("sa:admin")),
	};
	let start = deposit_calendar(&admin).await;
	let lead = "lead-1-0a1b2c3d";
	book(&panel, lead, start).await;
	assert_eq!(status_of(&panel, lead).await, BookingStatus::Held);

	let (status, _, read) = open(&app, Method::GET, &format!("/api/internal/brands/aquafix/leads/{lead}/pay"), &[], "").await;
	assert_eq!(status, StatusCode::OK, "{read}");
	let url = serde_json::from_str::<Value>(&read).unwrap()["url"].as_str().unwrap().to_owned();
	let path = url.strip_prefix(PAY_BASE).expect("on the public base").to_owned();
	let token = path.strip_prefix("/api/hooks/booking/native/pay/").expect("the pay redirect").to_owned();
	let calendar = &admin.get("/api/v1/calendars").await.1["calendars"][0]["id"];
	let appointments = format!(
		"/api/v1/calendars/{calendar}/appointments?from={}&to={}",
		start - SignedDuration::from_hours(1),
		start + SignedDuration::from_hours(1)
	);
	assert_eq!(
		admin.get(&appointments).await.1["appointments"][0]["pay_url"],
		json!(url),
		"the operator copies the link the landing sends to"
	);

	let (status, location, _) = open(&app, Method::GET, &path, &[], "").await;
	assert_eq!((status, location.as_deref()), (StatusCode::SEE_OTHER, Some("https://checkout.stripe.com/c/pay/cs_test_1")));
	let asked = fake.seen("/v1/checkout/sessions");
	let s = &asked[0];
	assert_eq!(s.auth.as_deref(), Some("Bearer sk_test_x"));
	let paid_page = format!("{PAY_BASE}/api/hooks/booking/native/paid/{token}");
	for (k, v) in [
		("mode", "payment"),
		("payment_method_types[0]", "card"),
		("line_items[0][quantity]", "1"),
		("line_items[0][price_data][currency]", "eur"),
		("line_items[0][price_data][unit_amount]", "2000"),
		("metadata[brand]", "aquafix"),
		("metadata[lead]", lead),
		("success_url", paid_page.as_str()),
		("cancel_url", paid_page.as_str()),
	] {
		assert_eq!(s.get(k), Some(v), "{k}: {s:?}");
	}
	assert!(s.get("expires_at").is_some());
	open(&app, Method::GET, &path, &[], "").await;
	let again = fake.seen("/v1/checkout/sessions");
	assert_eq!((again.len(), again[1].key.as_ref()), (2, s.key.as_ref()), "one hold, one session: the same idempotency key");
	assert!(s.key.is_some());
	let forged = format!("/api/hooks/booking/native/pay/{token}x");
	assert_eq!(open(&app, Method::GET, &forged, &[], "").await.0, StatusCode::NOT_FOUND);

	let body = completed("evt_1", lead, "pi_1");
	let now = Timestamp::now().as_second();
	for bad in ["", &signature(&body, now, "whsec_other"), &signature(&body, now - 600, WHSEC), "t=1,v1=zz"] {
		assert_eq!(hook(&app, &body, bad).await.0, StatusCode::UNAUTHORIZED, "{bad}");
	}
	assert_eq!(status_of(&panel, lead).await, BookingStatus::Held);
	let (status, answer) = hook(&app, &body, &signature(&body, now, WHSEC)).await;
	assert_eq!(status, StatusCode::OK, "{answer}");
	assert_eq!(status_of(&panel, lead).await, BookingStatus::Booked);
	assert_eq!(hook(&app, &body, &signature(&body, now, WHSEC)).await.0, StatusCode::OK, "Stripe delivers again");
	assert_eq!(journaled(&db, "booking.paid").await, 1);
	assert!(fake.seen("/v1/refunds").is_empty());

	let other = json!({"id": "evt_2", "type": "charge.refunded", "data": {"object": {}}}).to_string();
	assert_eq!(hook(&app, &other, &signature(&other, now, WHSEC)).await.0, StatusCode::OK, "another event: nothing to do");

	let (status, _, page) = open(&app, Method::GET, &format!("/api/hooks/booking/native/paid/{token}"), &[], "").await;
	assert_eq!(status, StatusCode::OK);
	assert!(page.contains("booked"), "{page}");
	assert!(page.contains("10:00"), "{page}");
	assert!(page.contains("+33473000000"), "{page}");
	assert!(!page.contains("<script"));
	let (status, _, body) = open(&app, Method::GET, &format!("/api/internal/brands/aquafix/leads/{lead}/pay"), &[], "").await;
	assert_eq!((status, body.as_str()), (StatusCode::NOT_FOUND, r#"{"error":"not_held"}"#), "booked: nothing to pay");
	assert_eq!(admin.get(&appointments).await.1["appointments"][0]["pay_url"], Value::Null, "nor for the operator");
	let (status, location, _) = open(&app, Method::GET, &path, &[], "").await;
	assert_eq!(
		(status, location),
		(StatusCode::SEE_OTHER, Some(format!("/api/hooks/booking/native/paid/{token}"))),
		"the pay link, once paid: the page"
	);
}

#[tokio::test]
async fn a_deposit_paid_for_a_slot_no_longer_held_is_refunded_until_stripe_takes_it() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	let conductor = Conductor::new("k1");
	let (fake, stripe) = fake_stripe().await;
	let app = app(panel.clone(), &conductor).layer(Extension(Arc::new(stripe)));
	let admin = Client {
		app: &app,
		conductor: &conductor,
		who: As::user(alias("sa:admin")),
	};
	let start = deposit_calendar(&admin).await;
	let (late, other) = ("lead-1-0a1b2c3d", "lead-2-0a1b2c3d");
	book(&panel, late, start).await;
	let (status, body) = admin.post(&format!("/api/v1/leads/aquafix/{late}/booking/status"), json!({"status": "canceled"})).await;
	assert_eq!(status, StatusCode::CREATED, "{body}");
	book(&panel, other, start).await;
	assert_eq!(status_of(&panel, other).await, BookingStatus::Held, "Ana's again");

	fake.refunds_failing.store(1, Ordering::SeqCst);
	let body = completed("evt_9", late, "pi_9");
	let now = Timestamp::now().as_second();
	assert_eq!(hook(&app, &body, &signature(&body, now, WHSEC)).await.0, StatusCode::INTERNAL_SERVER_ERROR, "Stripe retries");
	assert_eq!(hook(&app, &body, &signature(&body, now, WHSEC)).await.0, StatusCode::OK);
	let refunds = fake.seen("/v1/refunds");
	assert_eq!(refunds.len(), 2);
	assert_eq!(
		(refunds[0].get("payment_intent"), refunds[0].key.as_ref()),
		(Some("pi_9"), refunds[1].key.as_ref()),
		"one refund, asked twice"
	);
	assert_eq!(hook(&app, &body, &signature(&body, now, WHSEC)).await.0, StatusCode::OK);
	assert_eq!(fake.seen("/v1/refunds").len(), 3, "a redelivery asks again, under the same key");
	assert_eq!((journaled(&db, "booking.paid").await, journaled(&db, "booking.refunded").await), (1, 1));
	assert_eq!((status_of(&panel, late).await, status_of(&panel, other).await), (BookingStatus::Canceled, BookingStatus::Held));
}
