//! What a worker's texts to the customer are written from: the language of the page the lead was
//! sent from (`lead.created`'s `locale`) and the brand's name as its landing declares it
//! (`brand.declared`), both on the worker's job.

use axum::http::StatusCode;
use jiff::{SignedDuration, Timestamp, ToSpan, tz::TimeZone};
use panel::testing::{Conductor, TestDb, batch, event, grant, panel};
use panel_core::calendar::start_at;
use panel_server::testing::{As, Client, alias, app};
use sa_auth::SourceKind;
use serde_json::{Value, json};
use uuid::Uuid;

const LEAD: &str = "lead-9-0a1b2c3d";

#[tokio::test]
async fn a_job_carries_the_customer_s_language_and_the_brand_s_declared_name() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	let conductor = Conductor::new("k1");
	let app = app(panel.clone(), &conductor);
	let admin = Client {
		app: &app,
		conductor: &conductor,
		who: As::user(alias("sa:admin")),
	};
	let settings = json!({"duration_minutes": 60, "step_minutes": 30, "buffer_minutes": 0, "notice_minutes": 60, "horizon_days": 14, "prepay": null, "routing": {"explore_bp": 0, "window_days": 90, "maturity_days": 14, "prior_assignments": 5, "currency": "EUR"}});
	let (status, made) = admin
		.post(
			"/api/v1/calendars",
			json!({"brand": "aquafix", "name": "Plumbing", "time_zone": "Europe/Paris", "settings": settings, "places": ["royat"]}),
		)
		.await;
	assert_eq!(status, StatusCode::CREATED, "{made}");
	let id = made["id"].as_i64().unwrap();
	let worker_sub = Uuid::now_v7();
	let (_, worker) = admin
		.post("/api/v1/workers", json!({"name": "Ana", "email": format!("{}@example.com", worker_sub.simple())}))
		.await;
	let every_day = json!([{"days": ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"], "opens": "08:00", "closes": "20:00"}]);
	let member = json!({"hours": every_day, "time_off": [], "active": true, "coverage": "all", "priority_bp": 10000});
	assert_eq!(admin.put(&format!("/api/v1/calendars/{id}/workers/{}", worker["id"]), member).await.0, StatusCode::OK);
	let native = json!({"settings": {"booking": {"default": "native", "providers": {}}}});
	assert_eq!(admin.put("/api/v1/places/aquafix/royat/settings", native).await.0, StatusCode::OK);

	let paris = TimeZone::get("Europe/Paris").unwrap();
	let day = Timestamp::now().to_zoned(paris.clone()).date().checked_add(3.days()).unwrap();
	let start = start_at(&paris, day, "10:00").unwrap();
	let brand = json!({"brandId": "aquafix"});
	let subject = json!({"brandId": "aquafix", "locationId": "royat", "leadId": LEAD});
	let site = grant("aquafix-site", SourceKind::Site, &["aquafix"]);
	let ingest = |events: Vec<Value>| {
		let panel = panel.clone();
		let site = site.clone();
		async move { panel.ingest(&site, &batch("aquafix-site", &events), Timestamp::now()).await.unwrap() }
	};
	let refused = ingest(vec![
		event(
			"lead.created",
			Timestamp::now(),
			"site",
			json!({"brandId": "aquafix", "leadId": "lead-1-x"}),
			json!({"channel": "form", "locale": "fr-FR"}),
		),
		event("brand.declared", Timestamp::now(), "site", subject.clone(), json!({"name": "Aquafix"})),
		event("brand.declared", Timestamp::now(), "site", brand.clone(), json!({"name": " "})),
	])
	.await;
	assert!(
		refused.iter().all(|v| matches!(v.outcome, panel::Outcome::Rejected(_))),
		"a locale is a language, a brand's name is the brand's and said: {refused:?}"
	);

	let mut created = event(
		"lead.created",
		Timestamp::now(),
		"site",
		subject.clone(),
		json!({"channel": "form", "flow": "quote", "locale": "fr"}),
	);
	created["pii"] = json!({"name": "Jean Dupont", "phone": "+33612345678"});
	let requested = event(
		"booking.requested",
		Timestamp::now(),
		"site",
		subject,
		json!({"lead_ref": LEAD, "provider": "native", "start_at": start.to_string()}),
	);
	let got = ingest(vec![created, requested]).await;
	assert!(got.iter().all(|v| v.outcome == panel::Outcome::Accepted { unregistered: false }), "{got:?}");

	let ana = Client {
		app: &app,
		conductor: &conductor,
		who: As::User(worker_sub, alias("sa:contractor")),
	};
	let jobs = format!("/api/v1/jobs?from={}&to={}", start - SignedDuration::from_hours(1), start + SignedDuration::from_hours(1));
	let job = |body: Value| (body["jobs"][0]["locale"].clone(), body["jobs"][0]["brand_name"].clone());
	assert_eq!(job(ana.get(&jobs).await.1), (json!("fr"), Value::Null), "no landing has said the brand's name yet");

	let earlier = Timestamp::now() - SignedDuration::from_hours(1);
	let got = ingest(vec![
		event("brand.declared", Timestamp::now(), "site", brand.clone(), json!({"name": "Aquafix"})),
		event("brand.declared", earlier, "site", brand, json!({"name": "AquaFix old"})),
	])
	.await;
	assert!(got.iter().all(|v| v.outcome == panel::Outcome::Accepted { unregistered: false }), "{got:?}");
	assert_eq!(job(ana.get(&jobs).await.1), (json!("fr"), json!("Aquafix")), "the latest declaration, whatever arrived last");
}
