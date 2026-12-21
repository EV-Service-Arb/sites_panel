//! Stripe Checkout, the card rail of a held slot's deposit ([`panel::deposit`]): the landing's
//! pay link, the redirect to a Checkout Session, the page the visitor comes back to, and the
//! webhook that journals a payment (and refunds one paid for a slot no longer held for it).
//!
//! ```text
//! GET  /api/internal/brands/{brand}/leads/{lead}/pay   {url} while held; else 404 {"error":"not_held"}
//! GET  /api/hooks/booking/native/pay/{token}           303 → a Checkout Session; not held: 303 → the page
//! GET  /api/hooks/booking/native/paid/{token}          the slot as it stands: HTML, no script
//! POST /api/hooks/booking/stripe                       Stripe-Signature; checkout.session.completed → the panel
//! ```
//!
//! Every POST to Stripe carries an `Idempotency-Key`: one session per hold, one refund per
//! payment. Without `STRIPE_*` and `PANEL_PUBLIC_PAY_BASE` none of this answers but with 404s.

use std::{collections::BTreeMap, sync::Arc, time::Duration};

use axum::{
	Extension, Json, Router,
	body::{Body as Raw, to_bytes},
	error_handling::HandleErrorLayer,
	extract::{Path, State},
	http::{HeaderMap, HeaderValue, StatusCode, header},
	response::{Html, IntoResponse, Redirect, Response},
	routing::{get, post},
};
use eyre::WrapErr;
use hmac::{KeyInit, Mac};
use jiff::{SignedDuration, Timestamp};
use panel::{
	Panel,
	deposit::{Held, Page, Payment, Refunder, Settled},
};
use panel_core::{booking::BookingStatus, ids::LeadId};
use sa_wire::ids::BrandId;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::Sha256;
use tokio::sync::Semaphore;
use tower::{BoxError, ServiceBuilder, limit::GlobalConcurrencyLimitLayer};
use tower_http::timeout::TimeoutLayer;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::booking::MAX_HOOK_BODY;

/// Stripe's API origin.
pub const API_BASE: &str = "https://api.stripe.com";

/// How old a webhook's signed timestamp may be, as Stripe's own libraries take it.
const TOLERANCE_SECS: i64 = 300;

/// A Checkout Session's life past its hold: Stripe's floor is 30 minutes from creation, which is
/// before the hold ends. Paid past the hold, a deposit is late (`panel::deposit`).
const SESSION_PAST_HOLD: SignedDuration = SignedDuration::from_mins(31);

const HOOKS_CONCURRENT: usize = 8;
const HOOK_TIMEOUT: Duration = Duration::from_secs(10);

/// The deposit routes find Stripe here; without it they answer 404.
type MaybeStripe = Option<Extension<Arc<Stripe>>>;

/// One Stripe account, as the panel calls it and checks its webhooks.
#[derive(Clone)]
pub struct Stripe {
	http: reqwest::Client,
	api: String,
	secret_key: Arc<Zeroizing<String>>,
	webhook_secret: Arc<Zeroizing<String>>,
	/// The public origin the pay links are on (the conductor's, which forwards `/api/hooks/booking`).
	pay_base: String,
}
impl Stripe {
	/// `api_base`: [`API_BASE`], or a test's fake.
	pub fn try_new(api_base: &str, secret_key: &str, webhook_secret: &str, pay_base: &str) -> eyre::Result<Self> {
		let _ = rustls::crypto::ring::default_provider().install_default(); //IGNORED_ERROR: Err is "a provider is already installed", which is all reqwest needs
		let http = reqwest::Client::builder()
			.connect_timeout(Duration::from_secs(5))
			.timeout(Duration::from_secs(8))
			.redirect(reqwest::redirect::Policy::none())
			.build()?;
		Ok(Self {
			http,
			api: api_base.trim_end_matches('/').to_owned(),
			secret_key: Arc::new(Zeroizing::new(secret_key.to_owned())),
			webhook_secret: Arc::new(Zeroizing::new(webhook_secret.to_owned())),
			pay_base: pay_base.trim_end_matches('/').to_owned(),
		})
	}

	async fn post(&self, path: &str, key: Uuid, form: String) -> eyre::Result<Value> {
		let res = self
			.http
			.post(format!("{}{path}", self.api))
			.bearer_auth(self.secret_key.as_str())
			.header("Idempotency-Key", key.to_string())
			.header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
			.body(form)
			.send()
			.await
			.wrap_err_with(|| format!("Stripe {path}: no answer"))?;
		let status = res.status();
		let body: Value = res.json().await.wrap_err_with(|| format!("Stripe {path} answered {status}, not JSON"))?;
		if status.is_success() {
			return Ok(body);
		}
		let said = |k: &str| body["error"][k].as_str().unwrap_or("").to_owned(); //IGNORED_ERROR: an error object without one of them still names the status
		Err(Refused {
			status,
			code: said("code"),
			message: said("message"),
		})
		.wrap_err_with(|| format!("Stripe {path}"))
	}

	/// Where a lead's deposit is paid: the pay redirect, under the public base.
	pub(crate) fn pay_url(&self, panel: &Panel, brand: &BrandId, lead: &LeadId) -> String {
		format!("{}/api/hooks/booking/native/pay/{}", self.pay_base, panel.pay_token(brand, lead))
	}

	/// A Checkout Session for a held slot's deposit: its URL. One per hold, however often asked.
	async fn checkout(&self, brand: &BrandId, lead: &LeadId, token: &str, held: &Held) -> eyre::Result<String> {
		let key = panel::derived_id(
			b"sa-panel/checkout/v1/",
			&[brand.as_str().as_bytes(), lead.as_str().as_bytes(), &held.hold_until.as_microsecond().to_be_bytes()],
		);
		let back = format!("{}/api/hooks/booking/native/paid/{token}", self.pay_base);
		let form = url::form_urlencoded::Serializer::new(String::new())
			.append_pair("mode", "payment")
			.append_pair("payment_method_types[0]", "card")
			.append_pair("line_items[0][quantity]", "1")
			.append_pair("line_items[0][price_data][currency]", &held.prepay.currency.to_lowercase())
			.append_pair("line_items[0][price_data][unit_amount]", &held.prepay.amount_cents.to_string())
			.append_pair("line_items[0][price_data][product_data][name]", "Deposit for your appointment")
			.append_pair("metadata[brand]", brand.as_str())
			.append_pair("metadata[lead]", lead.as_str())
			.append_pair("success_url", &back)
			.append_pair("cancel_url", &back)
			.append_pair("expires_at", &(held.hold_until + SESSION_PAST_HOLD).as_second().to_string())
			.finish();
		let session = self.post("/v1/checkout/sessions", key, form).await?;
		Ok(session["url"].as_str().ok_or_else(|| eyre::eyre!("Stripe's Checkout Session has no url: {session}"))?.to_owned())
	}

	/// Whether `Stripe-Signature` signs `body` under the endpoint's secret, recently enough.
	fn signed(&self, header: Option<&str>, body: &[u8], now: Timestamp) -> bool {
		let Some(header) = header else { return false };
		let mut t = None;
		let mut v1 = Vec::new();
		for part in header.split(',') {
			match part.trim().split_once('=') {
				Some(("t", v)) => t = Some(v),
				Some(("v1", v)) => v1.push(v),
				_ => {}
			}
		}
		let Some(t) = t else { return false };
		if t.parse::<i64>().map_or(true, |t| (now.as_second() - t).abs() > TOLERANCE_SECS) {
			return false;
		}
		v1.into_iter().filter_map(|s| hex::decode(s).ok()).any(|sig| {
			let mut mac = <hmac::Hmac<Sha256> as KeyInit>::new_from_slice(self.webhook_secret.as_bytes()).expect("HMAC accepts any key length");
			mac.update(t.as_bytes());
			mac.update(b".");
			mac.update(body);
			mac.verify_slice(&sig).is_ok()
		})
	}
}

impl Refunder for Stripe {
	/// Gives a payment back whole, under `key`: a refund asked again is the same refund.
	async fn refund(&self, payment_intent: &str, key: Uuid) -> eyre::Result<()> {
		let form = url::form_urlencoded::Serializer::new(String::new()).append_pair("payment_intent", payment_intent).finish();
		match self.post("/v1/refunds", key, form).await {
			Ok(refund) => {
				tracing::info!(payment_intent, refund = refund["id"].as_str(), status = refund["status"].as_str(), "deposit refunded");
				Ok(())
			}
			// Refunded already, past the 24 hours Stripe keeps a key.
			Err(e) if e.downcast_ref::<Refused>().is_some_and(|r| r.code == "charge_already_refunded") => Ok(()),
			Err(e) => Err(e),
		}
	}
}

/// The pay redirect, the paid page and the webhook: mounted without an assertion, on their own
/// budget; the edge rate-limits `/api/hooks` per client IP.
pub fn hooks(panel: Panel) -> Router {
	let layers = ServiceBuilder::new()
		.layer(HandleErrorLayer::new(|_: BoxError| async { (StatusCode::SERVICE_UNAVAILABLE, Json(json!({ "error": "busy" }))) }))
		.load_shed()
		.layer(GlobalConcurrencyLimitLayer::with_semaphore(Arc::new(Semaphore::new(HOOKS_CONCURRENT))))
		.layer(TimeoutLayer::with_status_code(StatusCode::SERVICE_UNAVAILABLE, HOOK_TIMEOUT));
	Router::new()
		.route("/api/hooks/booking/native/pay/{token}", get(pay))
		.route("/api/hooks/booking/native/paid/{token}", get(paid))
		.route("/api/hooks/booking/stripe", post(webhook))
		.layer(layers)
		.with_state(panel)
}

/// Stripe's refusal, in its own words.
#[derive(Debug, thiserror::Error)]
#[error("Stripe answered {status}: {code}: {message}")]
struct Refused {
	status: reqwest::StatusCode,
	code: String,
	message: String,
}

impl std::fmt::Debug for Stripe {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.debug_struct("Stripe").field("api", &self.api).field("pay_base", &self.pay_base).finish_non_exhaustive()
	}
}

fn not_held() -> Response {
	(StatusCode::NOT_FOUND, Json(json!({ "error": "not_held" }))).into_response()
}

fn failed(e: &eyre::Report, what: &str) -> Response {
	crate::report(e, what);
	(StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": "internal error" }))).into_response()
}

/// The landing's read, server-side: where to send the visitor while the lead's slot is held.
pub(crate) async fn pay_link(State(panel): State<Panel>, stripe: MaybeStripe, Path((brand, lead)): Path<(String, String)>) -> Response {
	let (Some(Extension(stripe)), Ok(brand), Ok(lead)) = (stripe, BrandId::parse(&brand), LeadId::parse(&lead)) else {
		return not_held();
	};
	match panel.held_deposit(&brand, &lead, Timestamp::now()).await {
		Ok(Some(_)) => Json(json!({ "url": stripe.pay_url(&panel, &brand, &lead) })).into_response(),
		Ok(None) => not_held(),
		Err(e) => failed(&e, "a pay link"),
	}
}

async fn pay(State(panel): State<Panel>, stripe: MaybeStripe, Path(token): Path<String>) -> Response {
	let (Some(Extension(stripe)), Some((brand, lead))) = (stripe, panel.paying(&token)) else {
		return page(StatusCode::NOT_FOUND, "This link is not valid", "", false);
	};
	match panel.held_deposit(&brand, &lead, Timestamp::now()).await {
		Ok(Some(held)) => match stripe.checkout(&brand, &lead, &token, &held).await {
			Ok(url) => Redirect::to(&url).into_response(),
			Err(e) => {
				crate::report(&e, "a Checkout Session");
				page(StatusCode::BAD_GATEWAY, "Payment is not available right now", "<p>Please try again in a minute.</p>", false)
			}
		},
		Ok(None) => Redirect::to(&format!("/api/hooks/booking/native/paid/{token}")).into_response(),
		Err(e) => failed(&e, "a pay redirect"),
	}
}

async fn paid(State(panel): State<Panel>, Path(token): Path<String>) -> Response {
	let Some((brand, lead)) = panel.paying(&token) else {
		return page(StatusCode::NOT_FOUND, "This link is not valid", "", false);
	};
	let p = match panel.deposit_page(&brand, &lead).await {
		Ok(Some(p)) => p,
		Ok(None) => return page(StatusCode::NOT_FOUND, "This link is not valid", "", false),
		Err(e) => return failed(&e, "a paid page"),
	};
	let slot = p.start.map(|s| when(&p, s)).unwrap_or_default();
	let call = p
		.phone
		.as_deref()
		.map(escape)
		.map(|ph| format!("<p>To change or cancel, call <a href=\"tel:{ph}\">{ph}</a>.</p>"))
		.unwrap_or_default();
	match p.status {
		BookingStatus::Booked | BookingStatus::Done | BookingStatus::NoShow => page(StatusCode::OK, "Your appointment is booked", &format!("<p>{slot}</p>{call}"), false),
		BookingStatus::Held => {
			let until = p.hold_until.map(|h| when(&p, h)).unwrap_or_default();
			let body = format!(
				"<p>{slot}</p><p>Held for you until {until}.</p><p><a href=\"/api/hooks/booking/native/pay/{token}\">Pay the deposit</a></p><p>Paid already? This page updates in a few seconds.</p>{call}"
			);
			page(StatusCode::OK, "Waiting for your deposit", &body, true)
		}
		BookingStatus::None | BookingStatus::Requested | BookingStatus::Canceled => page(
			StatusCode::OK,
			"This slot is no longer held for you",
			&format!("<p>If you paid a deposit for it, it is refunded.</p>{call}"),
			false,
		),
	}
}

/// An instant in the calendar's zone, as a visitor reads it.
fn when(p: &Page, at: Timestamp) -> String {
	match &p.time_zone {
		Some(tz) => format!(
			"{} ({})",
			at.to_zoned(tz.clone()).strftime("%A %-d %B %Y, %H:%M"),
			tz.iana_name().expect("a calendar's zone is resolved from its IANA name")
		),
		None => at.strftime("%Y-%m-%d %H:%M UTC").to_string(),
	}
}

fn escape(s: &str) -> String {
	s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// A page of ours: no script, nothing loaded; `refresh`: again in 5 seconds.
fn page(status: StatusCode, title: &str, body: &str, refresh: bool) -> Response {
	let refresh = if refresh { "<meta http-equiv=refresh content=5>" } else { "" };
	let html = format!(
		"<!doctype html><html lang=en><meta charset=utf-8><meta name=viewport content=\"width=device-width,initial-scale=1\">{refresh}<title>{title}</title><h1>{title}</h1>{body}</html>"
	);
	let mut res = (status, Html(html)).into_response();
	res.headers_mut().insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("default-src 'none'"));
	res.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
	res
}

#[derive(Deserialize)]
struct Event {
	id: String,
	r#type: String,
	data: EventData,
}

#[derive(Deserialize)]
struct EventData {
	object: Value,
}

#[derive(Deserialize)]
struct Session {
	payment_status: String,
	payment_intent: Option<String>,
	amount_total: i64,
	currency: String,
	#[serde(default)]
	metadata: BTreeMap<String, String>,
}

async fn webhook(State(panel): State<Panel>, stripe: MaybeStripe, headers: HeaderMap, body: Raw) -> Response {
	let Some(Extension(stripe)) = stripe else {
		return (StatusCode::NOT_FOUND, Json(json!({ "error": "not_found" }))).into_response();
	};
	let bad = |why: String| (StatusCode::BAD_REQUEST, Json(json!({ "error": why }))).into_response();
	let Ok(body) = to_bytes(body, MAX_HOOK_BODY).await else {
		return (StatusCode::PAYLOAD_TOO_LARGE, Json(json!({ "error": "the body is too large or did not arrive" }))).into_response();
	};
	let now = Timestamp::now();
	if !stripe.signed(headers.get("stripe-signature").and_then(|v| v.to_str().ok()), &body, now) {
		tracing::warn!("Stripe webhook: signature refused");
		return (StatusCode::UNAUTHORIZED, Json(json!({ "error": "unauthorized" }))).into_response();
	}
	let event: Event = match serde_json::from_slice(&body) {
		Ok(e) => e,
		Err(e) => return bad(format!("not a Stripe event: {e}")),
	};
	if event.r#type != "checkout.session.completed" {
		return Json(json!({ "ignored": event.r#type })).into_response();
	}
	let session: Session = match serde_json::from_value(event.data.object) {
		Ok(s) => s,
		Err(e) => return bad(format!("not a Checkout Session: {e}")),
	};
	let (Some(brand), Some(lead)) = (session.metadata.get("brand"), session.metadata.get("lead")) else {
		// A session of the account's that is no deposit of ours.
		return Json(json!({ "ignored": "no brand and lead in its metadata" })).into_response();
	};
	let (Ok(brand), Ok(lead)) = (BrandId::parse(brand), LeadId::parse(lead)) else {
		return bad("metadata.brand and metadata.lead name no lead".into());
	};
	if session.payment_status != "paid" {
		tracing::warn!(event = event.id, status = session.payment_status, "Stripe: a deposit's session completed unpaid");
		return Json(json!({ "ignored": "not paid" })).into_response();
	}
	let Some(payment_intent) = session.payment_intent else {
		return bad("a paid session without its payment_intent".into());
	};
	let payment = Payment {
		event: event.id,
		brand,
		lead,
		external_ref: payment_intent,
		amount_cents: session.amount_total,
		currency: session.currency.to_uppercase(),
	};
	let settled = match panel.deposit_paid(&payment, now).await {
		Ok(s) => s,
		Err(e) => return failed(&e, "a Stripe deposit"),
	};
	match settled {
		Settled::Booked => Json(json!({ "settled": "booked" })).into_response(),
		Settled::Duplicate => Json(json!({ "settled": "duplicate" })).into_response(),
		// Journaled first: a 5xx has Stripe deliver again, and the refund is asked again under its key.
		Settled::Refund { key } => match stripe.refund(&payment.external_ref, key).await {
			Ok(()) => Json(json!({ "settled": "refunded" })).into_response(),
			Err(e) => failed(&e, "a deposit's refund"),
		},
	}
}
