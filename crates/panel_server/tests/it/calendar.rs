//! Calendars over HTTP, on the real router and a throwaway SQLite file: an operator's calendar,
//! workers and their week, refused as the API says; the native default only for a place in a
//! calendar; the free starts a landing reads; the appointments as a calendar shows them, PII and
//! GMBs as for every read; a worker's own jobs once their verified email binds them.

use axum::http::{Method, StatusCode};
use jiff::{SignedDuration, Timestamp, ToSpan, tz::TimeZone};
use panel::testing::{Conductor, TestDb, batch, event, grant, panel};
use panel_core::calendar::start_at;
use panel_server::testing::{As, Client, alias, app, raw};
use sa_auth::{PermissionSet, SourceKind};
use serde_json::{Value, json};
use uuid::Uuid;

const LEAD: &str = "lead-7-0a1b2c3d";

fn settings() -> Value {
	json!({"duration_minutes": 60, "step_minutes": 30, "buffer_minutes": 0, "notice_minutes": 60, "horizon_days": 14, "prepay": null, "routing": {"explore_bp": 0, "window_days": 90, "maturity_days": 14, "prior_assignments": 5, "currency": "EUR"}})
}

#[tokio::test]
async fn an_operator_runs_a_calendar_and_a_worker_sees_their_jobs() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	let conductor = Conductor::new("k1");
	let app = app(panel.clone(), &conductor);
	let admin = Client {
		app: &app,
		conductor: &conductor,
		who: As::user(alias("sa:admin")),
	};

	let mut without_prepay = settings();
	without_prepay.as_object_mut().unwrap().remove("prepay");
	let calendar = |settings: Value, tz: &str, places: Value| json!({"brand": "aquafix", "name": "Plumbing · Clermont", "time_zone": tz, "settings": settings, "places": places});
	assert_eq!(
		admin.post("/api/v1/calendars", calendar(without_prepay, "Europe/Paris", json!(["royat"]))).await.0,
		StatusCode::BAD_REQUEST,
		"no default: prepay is said"
	);
	let mut short = settings();
	short["duration_minutes"] = json!(3);
	let (status, body) = admin.post("/api/v1/calendars", calendar(short, "Mars/Olympus", json!(["royat"]))).await;
	assert_eq!((status, body["code"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("invalid_calendar")), "{body}");
	assert!(body["error"].as_str().unwrap().contains("duration_minutes"), "{body}");
	assert!(body["error"].as_str().unwrap().contains("time_zone"), "{body}");
	let (status, made) = admin.post("/api/v1/calendars", calendar(settings(), "Europe/Paris", json!(["royat"]))).await;
	assert_eq!(status, StatusCode::CREATED, "{made}");
	let id = made["id"].as_i64().unwrap();
	let (status, body) = admin.post("/api/v1/calendars", calendar(settings(), "Europe/Paris", json!(["royat"]))).await;
	assert_eq!((status, body["code"].as_str()), (StatusCode::CONFLICT, Some("place_taken")));

	let worker_sub = Uuid::now_v7();
	let email = format!("{}@Example.com", worker_sub.simple());
	let (status, worker) = admin.post("/api/v1/workers", json!({"name": "Ana", "email": email})).await;
	assert_eq!(status, StatusCode::CREATED, "{worker}");
	assert_eq!((worker["email"].as_str(), &worker["signed_in"]), (Some(email.to_lowercase().as_str()), &json!(false)));
	assert_eq!(admin.post("/api/v1/workers", json!({"name": "Ana bis", "email": email})).await.1["code"], "email_taken");
	let w = worker["id"].as_i64().unwrap();
	let every_day = json!([{"days": ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"], "opens": "08:00", "closes": "20:00"}]);
	let member = format!("/api/v1/calendars/{id}/workers/{w}");
	let (status, body) = admin
		.put(
			&member,
			json!({"hours": [{"days": ["Monday"], "opens": "18:00", "closes": "08:00"}], "time_off": [], "active": true, "coverage": "all", "priority_bp": 10000}),
		)
		.await;
	assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
	assert!(body["error"].as_str().unwrap().contains("hours[0].closes"), "{body}");
	let (status, body) = admin
		.put(&member, json!({"hours": every_day, "time_off": [], "active": true, "coverage": "all", "priority_bp": 10000}))
		.await;
	assert_eq!(status, StatusCode::OK, "{body}");
	assert_eq!(body["workers"][0]["name"], "Ana");
	let stale = json!({"name": "x", "time_zone": "Europe/Paris", "settings": settings(), "places": ["royat"], "expected_updated_at": "2020-01-01T00:00:00Z"});
	assert_eq!(admin.put(&format!("/api/v1/calendars/{id}"), stale).await.1["code"], "stale");

	let native = json!({"settings": {"booking": {"default": "native", "providers": {}}}});
	assert_eq!(admin.put("/api/v1/places/aquafix/royat/settings", native.clone()).await.0, StatusCode::OK);
	let (status, body) = admin.put("/api/v1/places/aquafix/chamalieres/settings", native).await;
	assert_eq!((status, body["code"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("native_without_calendar")));

	// Three days on, 10:00 in Paris.
	let paris = TimeZone::get("Europe/Paris").unwrap();
	let day = Timestamp::now().to_zoned(paris.clone()).date().checked_add(3.days()).unwrap();
	let start = start_at(&paris, day, "10:00").unwrap();
	let nobody = Client {
		app: &app,
		conductor: &conductor,
		who: As::Nobody,
	};
	let slots = format!("/api/internal/brands/aquafix/locations/royat/slots?from={day}&days=2");
	let (status, read) = nobody.get(&slots).await;
	assert_eq!(status, StatusCode::OK, "{read}");
	assert_eq!(
		(&read["time_zone"], &read["duration_minutes"], &read["prepay"]),
		(&json!("Europe/Paris"), &json!(60), &Value::Null)
	);
	assert_eq!(read["days"].as_array().unwrap().len(), 2);
	assert_eq!(read["days"][0]["date"], json!(day.to_string()));
	assert!(read["days"][0]["starts"].as_array().unwrap().contains(&json!("10:00")), "{read}");
	let operator = format!("/api/v1/calendars/{id}/slots?from={day}&days=2");
	let (status, free) = admin.get(&operator).await;
	assert_eq!(status, StatusCode::OK, "{free}");
	assert_eq!((&free["time_zone"], free["days"].as_array().unwrap().len()), (&json!("Europe/Paris"), 2));
	let ten = |free: &Value| free["days"][0]["starts"].as_array().unwrap().iter().find(|s| s["time"] == "10:00").cloned();
	assert_eq!(ten(&free), Some(json!({"time": "10:00", "start_at": start.to_string(), "worker_ids": [w]})), "{free}");
	let times: Vec<Value> = free["days"][0]["starts"].as_array().unwrap().iter().map(|s| s["time"].clone()).collect();
	assert_eq!(json!(times), read["days"][0]["starts"], "the starts a landing is offered, each with who is free");
	assert_eq!(admin.get(&format!("/api/v1/calendars/{id}/slots?from={day}&days=32")).await.0, StatusCode::BAD_REQUEST);
	assert_eq!(
		nobody.get(&format!("/api/internal/brands/aquafix/locations/chamalieres/slots?from={day}&days=1")).await.1,
		json!({}),
		"no calendar"
	);
	for bad in ["days=0", "days=32", "days=x"] {
		assert_eq!(
			nobody.get(&format!("/api/internal/brands/aquafix/locations/royat/slots?from={day}&{bad}")).await.0,
			StatusCode::BAD_REQUEST,
			"{bad}"
		);
	}

	let subject = json!({"brandId": "aquafix", "locationId": "royat", "leadId": LEAD});
	let mut created = event("lead.created", Timestamp::now(), "site", subject.clone(), json!({"channel": "form", "flow": "quote"}));
	created["pii"] = json!({"name": "Jean Dupont", "phone": "+33612345678", "need": "fuite", "locality": "Royat"});
	let requested = event(
		"booking.requested",
		Timestamp::now(),
		"site",
		subject,
		json!({"lead_ref": LEAD, "provider": "native", "start_at": start.to_string()}),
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
	assert!(!nobody.get(&slots).await.1["days"][0]["starts"].as_array().unwrap().contains(&json!("10:00")), "taken");
	assert_eq!(ten(&admin.get(&operator).await.1), None, "taken, for the operator too");

	let window = format!("from={}&to={}", start - SignedDuration::from_hours(1), start + SignedDuration::from_hours(1));
	let (status, list) = admin.get(&format!("/api/v1/calendars/{id}/appointments?{window}")).await;
	assert_eq!(status, StatusCode::OK, "{list}");
	let a = &list["appointments"][0];
	assert_eq!(
		(&a["lead_id"], &a["booking"]["worker_id"], &a["booking"]["status"], &a["flow"]),
		(&json!(LEAD), &json!(w), &json!("booked"), &json!("quote"))
	);
	assert_eq!(a["pii"], json!({"name": "Jean Dupont", "phone": "+33612345678", "need": "fuite"}), "name, phone, need: no more");
	assert_eq!(a["assigned"]["by"], Value::Null, "the panel's own pick");
	let (status, free) = admin.get(&format!("/api/v1/calendars/{id}/appointments/aquafix/{LEAD}/free")).await;
	assert_eq!((status, &free["workers"]), (StatusCode::OK, &json!([])), "ana has it, and is the only one");
	let reader = Client {
		app: &app,
		conductor: &conductor,
		who: As::user(["sa:sites:work:read"].into_iter().collect::<PermissionSet>()),
	};
	assert!(
		reader.get(&format!("/api/v1/calendars/{id}/appointments?{window}")).await.1["appointments"][0]
			.get("pii")
			.is_none(),
		"no pii:see, no PII"
	);
	assert_eq!(
		admin.get(&format!("/api/v1/calendars/{id}/appointments?{window}&gmb=99")).await.1["appointments"],
		json!([]),
		"royat is no GMB 99's"
	);
	assert_eq!(admin.get(&format!("/api/v1/calendars?gmb=99")).await.1["calendars"], json!([]));

	let contractor = alias("sa:contractor");
	let ana = Client {
		app: &app,
		conductor: &conductor,
		who: As::User(worker_sub, contractor.clone()),
	};
	assert_eq!(ana.get("/api/v1/calendars").await.0, StatusCode::FORBIDDEN, "a worker reads their own jobs only");
	assert_eq!(
		ana.post(&format!("/api/v1/jobs/aquafix/{LEAD}/called"), json!({})).await.0,
		StatusCode::OK,
		"a worker's first call binds them, whichever route it is"
	);
	let (status, jobs) = ana.get(&format!("/api/v1/jobs?{window}")).await;
	assert_eq!(status, StatusCode::OK, "{jobs}");
	assert_eq!(
		(&jobs["worker"]["name"], &jobs["jobs"][0]["time_zone"]),
		(&json!("Ana"), &json!("Europe/Paris")),
		"who they are, and the clock their jobs are on"
	);
	assert_eq!(
		jobs["jobs"][0]["customer"],
		json!({"name": "Jean Dupont", "phone": "+33612345678", "need": "fuite", "locality": "Royat"})
	);
	panel.fan_out(Timestamp::now()).await.unwrap();
	let hub = Client {
		app: &app,
		conductor: &conductor,
		who: As::Conductor,
	};
	let notes = hub.get("/api/conductor/notifications?after=0&limit=50").await.1;
	let told: Vec<&Value> = notes["notes"].as_array().unwrap().iter().filter(|n| n["rule"] == "job").collect();
	let [job] = told.as_slice() else { panic!("one job told: {notes}") };
	assert_eq!((&job["person"], &job["link"]), (&json!(worker_sub), &json!("/sites/jobs")), "to ana, bound now; opening her jobs");
	assert!(job["text"]["en"]["text"].as_str().unwrap().starts_with("New job"), "{job}");
	assert_eq!(
		admin.get(&format!("/api/v1/workers/{w}")).await.1["signed_in"],
		json!(true),
		"bound by the first verified sign-in"
	);
	let stranger = Client {
		app: &app,
		conductor: &conductor,
		who: As::user(contractor),
	};
	assert_eq!(stranger.get(&format!("/api/v1/jobs?{window}")).await.1, json!({"worker": null, "jobs": []}));
	assert_eq!(
		stranger.post(&format!("/api/v1/jobs/aquafix/{LEAD}/status"), json!({"status": "done"})).await.0,
		StatusCode::NOT_FOUND
	);
	let close = format!("/api/v1/jobs/aquafix/{LEAD}/status");
	assert_eq!(ana.post(&close, json!({"status": "done"})).await.1["code"], "photo_required", "a done job shows its work");
	let photos = format!("/api/v1/jobs/aquafix/{LEAD}/photos");
	let image = [0xff, 0xda, 0x00, 0x02, 0x10, 0x20, 0xff, 0xd9];
	let jpeg = [&[0xff, 0xd8, 0xff, 0xe1, 0x00, 0x08][..], b"Exif\0\0", &image].concat();
	let upload = |who: As, kind: &'static str| {
		let (app, conductor, jpeg, photos) = (&app, &conductor, jpeg.clone(), photos.clone());
		async move { raw(app, conductor, &who, Method::POST, &format!("{photos}?role=work"), &[("content-type", kind)], jpeg).await }
	};
	assert_eq!(upload(ana.who.clone(), "text/plain").await.0, StatusCode::BAD_REQUEST);
	assert_eq!(upload(stranger.who.clone(), "image/jpeg").await.0, StatusCode::NOT_FOUND);
	let (status, added) = upload(ana.who.clone(), "image/jpeg").await;
	assert_eq!(status, StatusCode::OK);
	let added: Value = serde_json::from_slice(&added).unwrap();
	let photo = added["photo_id"].as_str().unwrap();
	let read = async |who: &As, uri: &str| raw(&app, &conductor, who, Method::GET, uri, &[], vec![]).await;
	assert_eq!(
		read(&ana.who, &format!("{photos}/{photo}")).await,
		(StatusCode::OK, [&[0xff, 0xd8][..], &image].concat()),
		"without its EXIF"
	);
	assert_eq!(read(&stranger.who, &format!("{photos}/{photo}")).await.0, StatusCode::NOT_FOUND);
	assert_eq!(
		read(&admin.who, &format!("/api/v1/leads/aquafix/{LEAD}/photos/{photo}")).await.0,
		StatusCode::OK,
		"the operator's"
	);
	assert_eq!(
		read(&reader.who, &format!("/api/v1/leads/aquafix/{LEAD}/photos/{photo}")).await.0,
		StatusCode::FORBIDDEN,
		"no pii:see"
	);
	assert_eq!(ana.post(&close, json!({"status": "done", "note": "Trap cleared"})).await.0, StatusCode::OK);
	let pay = format!("/api/v1/jobs/aquafix/{LEAD}/payment");
	let paid = json!({"amount": 11000, "currency": "EUR", "method": "card"});
	assert_eq!(ana.post(&pay, paid.clone()).await.1["code"], "commission_unsaid");
	let updated = admin.get(&format!("/api/v1/calendars/{id}")).await.1["workers"][0]["updated_at"].clone();
	let (status, body) = admin.put(&format!("{member}/commission"), json!({"commission_bp": 2500, "expected_updated_at": updated})).await;
	assert_eq!((status, &body["workers"][0]["commission_bp"]), (StatusCode::OK, &json!(2500)), "{body}");
	assert_eq!(ana.post(&pay, paid).await.0, StatusCode::OK);
	let mine = ana.get(&format!("/api/v1/jobs?{window}")).await.1;
	assert_eq!(
		(
			&mine["jobs"][0]["payments"][0]["method"],
			&mine["jobs"][0]["photos"][0]["role"],
			&mine["jobs"][0]["commission_bp"]
		),
		(&json!("card"), &json!("work"), &json!(2500))
	);
	let (status, me) = ana.get("/api/v1/jobs/me").await;
	assert_eq!(status, StatusCode::OK, "{me}");
	assert_eq!(me["worker"], json!({"id": w, "name": "Ana", "email": email.to_lowercase(), "phone": null}));
	let [theirs] = me["calendars"].as_array().unwrap().as_slice() else {
		panic!("ana's one calendar: {me}")
	};
	assert_eq!(
		(
			&theirs["calendar_id"],
			&theirs["name"],
			&theirs["time_zone"],
			&theirs["currency"],
			&theirs["active"],
			&theirs["coverage"],
			&theirs["commission_bp"],
			&theirs["hours"],
			&theirs["time_off"]
		),
		(
			&json!(id),
			&json!("Plumbing · Clermont"),
			&json!("Europe/Paris"),
			&json!("EUR"),
			&json!(true),
			&json!("all"),
			&json!(2500),
			&every_day,
			&json!([])
		)
	);
	assert_eq!(
		theirs["record"],
		json!({"assignments": 0, "done": 0, "no_show": 0, "open": 0, "paid": 0, "done_unpaid": 0, "billed": 0, "commission": 0}),
		"the job is days ahead: not counted yet"
	);
	for operators in [
		"rank",
		"priority_bp",
		"score_millicents",
		"ev_millicents",
		"mean_millicents",
		"measured_millicents",
		"explored_assignments",
		"shares",
		"weeks",
	] {
		assert!(theirs.get(operators).is_none(), "{operators}: the operator's to see");
		assert!(theirs["record"].get(operators).is_none(), "{operators}: the operator's to see");
	}
	assert_eq!(stranger.get("/api/v1/jobs/me").await.1, json!({"worker": null, "calendars": []}));
	let (status, page) = hub.get("/api/conductor/jobs?after=0&limit=50").await;
	assert_eq!(status, StatusCode::OK, "{page}");
	let [job] = page["jobs"].as_array().unwrap().as_slice() else {
		panic!("the lead once, at its latest: {page}")
	};
	assert_eq!(
		(&job["lead"], &job["worker"], &job["status"], &job["gmb"]),
		(&json!(LEAD), &json!({"id": w, "sub": worker_sub}), &json!("done"), &Value::Null)
	);
	assert!(job["done_at"].is_string(), "{job}");
	assert_eq!(hub.get(&format!("/api/conductor/jobs?after={}&limit=50", page["next"])).await.1["jobs"], json!([]));
	assert_eq!(
		ana.post(&format!("/api/v1/jobs/aquafix/{LEAD}/status"), json!({"status": "no_show"})).await.1["code"],
		"not_booked"
	);
	assert_eq!(
		admin.post(&format!("/api/v1/leads/aquafix/{LEAD}/booking/assign"), json!({"worker_id": w})).await.1["code"],
		"booking_done"
	);
	const PHONED: &str = "lead-2-0000000b";
	let phoned = event(
		"lead.created",
		Timestamp::now(),
		"site",
		json!({"brandId": "aquafix", "locationId": "royat", "leadId": PHONED}),
		json!({"channel": "form"}),
	);
	panel
		.ingest(&grant("aquafix-site", SourceKind::Site, &["aquafix"]), &batch("aquafix-site", &[phoned]), Timestamp::now())
		.await
		.unwrap();
	let (status, body) = admin
		.post(
			&format!("/api/v1/leads/aquafix/{PHONED}/booking/assign"),
			json!({"worker_id": w, "start_at": (start + SignedDuration::from_hours(3)).to_string()}),
		)
		.await;
	assert_eq!(status, StatusCode::CREATED, "a lead that never asked for a slot, waiting on the board, is given one: {body}");

	let current = admin.get(&format!("/api/v1/calendars/{id}")).await.1;
	let (status, body) = admin
		.delete(&format!("/api/v1/calendars/{id}"), Some(json!({"expected_updated_at": current["updated_at"]})))
		.await;
	assert_eq!(
		(status, body["code"].as_str()),
		(StatusCode::UNPROCESSABLE_ENTITY, Some("native_without_calendar")),
		"royat books natively"
	);
	assert_eq!(
		admin.get(&format!("/api/v1/calendars/{id}/history")).await.1["changes"].as_array().unwrap().len(),
		3,
		"create, the worker, their commission"
	);
}

/// Where a calendar's leads came from and what they became, by postal code, against the coverage
/// its workers say; and the conductor's selection of GMBs over the scheduling reads: a calendar
/// holding none of their places is not found.
#[tokio::test]
async fn a_calendar_s_leads_by_postal_code_and_the_reads_a_selection_of_gmbs_narrows() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	let conductor = Conductor::new("k1");
	let app = app(panel.clone(), &conductor);
	let admin = Client {
		app: &app,
		conductor: &conductor,
		who: As::user(alias("sa:admin")),
	};
	let (status, made) = admin
		.post(
			"/api/v1/calendars",
			json!({"brand": "aquafix", "name": "Plumbing · Clermont", "time_zone": "Europe/Paris", "settings": settings(), "places": ["royat"]}),
		)
		.await;
	assert_eq!(status, StatusCode::CREATED, "{made}");
	let id = made["id"].as_i64().unwrap();
	let w = admin.post("/api/v1/workers", json!({"name": "Ana", "email": "ana@example.com"})).await.1["id"].as_i64().unwrap();
	admin.post("/api/v1/workers", json!({"name": "Bea", "email": "bea@example.com"})).await;
	let (status, body) = admin
		.put(
			&format!("/api/v1/calendars/{id}/workers/{w}"),
			json!({"hours": [{"days": ["Monday"], "opens": "08:00", "closes": "18:00"}], "time_off": [], "active": true, "coverage": ["63130"], "priority_bp": 10000}),
		)
		.await;
	assert_eq!(status, StatusCode::OK, "{body}");
	assert_eq!(admin.put("/api/v1/places/aquafix/royat/gmb", json!({"gmb_id": 7})).await.0, StatusCode::OK);

	let created = |lead: &str, postal_code: Option<&str>| {
		let mut properties = json!({"channel": "form", "flow": "quote"});
		if let Some(c) = postal_code {
			properties["postal_code"] = json!(c);
		}
		event(
			"lead.created",
			Timestamp::now(),
			"site",
			json!({"brandId": "aquafix", "locationId": "royat", "leadId": lead}),
			properties,
		)
	};
	let got = panel
		.ingest(
			&grant("aquafix-site", SourceKind::Site, &["aquafix"]),
			&batch(
				"aquafix-site",
				&[
					created("lead-7-0a1b2c3d", Some("63130")),
					created("lead-7-0a1b2c3e", Some("63400")),
					created("lead-7-0a1b2c3f", Some("63130")),
					created("lead-7-0a1b2c40", None),
				],
			),
			Timestamp::now(),
		)
		.await
		.unwrap();
	assert!(got.iter().all(|v| v.outcome == panel::Outcome::Accepted { unregistered: false }), "{got:?}");

	let today = Timestamp::now().to_zoned(TimeZone::UTC).date();
	let (status, coverage) = admin.get(&format!("/api/v1/coverage?from={today}&to={today}")).await;
	assert_eq!(status, StatusCode::OK, "{coverage}");
	assert_eq!(
		coverage,
		json!({"calendars": [{"calendar_id": id, "areas": [
			{"postal_code": "63130", "leads": 2, "completed": 0},
			{"postal_code": "63400", "leads": 1, "completed": 0},
			{"postal_code": null, "leads": 1, "completed": 0},
		]}]}),
		"who covers each code is the calendar's own read"
	);
	assert_eq!(admin.get(&format!("/api/v1/coverage?from={today}&to={today}&gmb=7")).await.1, coverage);
	let yesterday = today.yesterday().unwrap();
	assert_eq!(
		admin.get(&format!("/api/v1/coverage?from={yesterday}&to={yesterday}")).await.1,
		json!({"calendars": [{"calendar_id": id, "areas": []}]}),
		"none came in then"
	);
	for none in ["gmb=99", "gmb="] {
		assert_eq!(admin.get(&format!("/api/v1/coverage?from={today}&to={today}&{none}")).await.1, json!({"calendars": []}), "{none}");
	}
	assert_eq!(admin.get(&format!("/api/v1/coverage?from={today}&to={yesterday}")).await.0, StatusCode::BAD_REQUEST);

	let names = |body: Value| body["workers"].as_array().unwrap().iter().map(|w| w["name"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
	assert_eq!(names(admin.get("/api/v1/workers").await.1), ["Ana", "Bea"]);
	assert_eq!(names(admin.get("/api/v1/workers?gmb=7").await.1), ["Ana"], "Bea is in no calendar of GMB 7");
	assert!(names(admin.get("/api/v1/workers?gmb=99").await.1).is_empty());

	let start_at = Timestamp::now() + SignedDuration::from_hours(48);
	for read in [
		format!("/api/v1/calendars/{id}/routing"),
		format!("/api/v1/calendars/{id}/routing/preview?start_at={start_at}&postal_code=63130"),
		format!("/api/v1/calendars/{id}/routing/workers/{w}"),
	] {
		let sep = if read.contains('?') { '&' } else { '?' };
		assert_eq!(admin.get(&read).await.0, StatusCode::OK, "{read}");
		assert_eq!(admin.get(&format!("{read}{sep}gmb=7")).await.0, StatusCode::OK, "{read}");
		assert_eq!(admin.get(&format!("{read}{sep}gmb=99")).await.0, StatusCode::NOT_FOUND, "{read}: holds no place of GMB 99");
	}
}
