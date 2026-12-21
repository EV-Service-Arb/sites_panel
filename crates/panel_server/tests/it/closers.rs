//! Who contacts the leads, and how fast: each person's leads of a window, by the journal's
//! `lead.contacted` and its writer.

use axum::http::StatusCode;
use jiff::{SignedDuration, Timestamp};
use panel::{
	operator::{Actor, StageMove},
	testing::{Conductor, TestDb, batch, event, grant, panel},
};
use panel_core::ids::LeadId;
use panel_server::testing::{As, Client, alias, app};
use sa_auth::SourceKind;
use sa_wire::ids::BrandId;
use serde_json::{Value, json};
use uuid::Uuid;

#[tokio::test]
async fn a_closer_is_whoever_contacted_a_lead_first() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	let conductor = Conductor::new("k1");
	let app = app(panel.clone(), &conductor);
	let (ana, bo) = (Uuid::now_v7(), Uuid::now_v7());
	let at = Timestamp::now() - SignedDuration::from_hours(1);
	let secs = |s| at + SignedDuration::from_secs(s);
	let leads: Vec<Value> = ["L-1", "L-2", "L-3", "L-4"]
		.iter()
		.map(|id| {
			event(
				"lead.created",
				at,
				"site",
				json!({"brandId": "aquafix", "locationId": "royat", "leadId": id}),
				json!({"channel": "form"}),
			)
		})
		.collect();
	panel
		.ingest(&grant("aquafix-site", SourceKind::Site, &["aquafix"]), &batch("aquafix-site", &leads), at)
		.await
		.unwrap();
	panel.saw_user(ana, Some("Ana"), "ana@x.io", at).await.unwrap();
	let brand = BrandId::parse("aquafix").unwrap();
	let lead = |id: &str| LeadId::parse(id).unwrap();
	let contact = || StageMove::Contacted { channel: None };
	panel.move_lead(Actor(ana), &brand, &lead("L-1"), contact(), secs(30)).await.unwrap();
	panel.move_lead(Actor(ana), &brand, &lead("L-2"), contact(), secs(90)).await.unwrap();
	panel.move_lead(Actor(bo), &brand, &lead("L-3"), contact(), secs(20)).await.unwrap();
	let quote = StageMove::Quoted { amount: None, currency: None };
	panel.move_lead(Actor(bo), &brand, &lead("L-1"), quote, secs(200)).await.unwrap();
	panel.move_lead(Actor(bo), &brand, &lead("L-1"), StageMove::Won { job_id: None }, secs(300)).await.unwrap();

	let reader = Client {
		app: &app,
		conductor: &conductor,
		who: As::user(alias("sa:admin")),
	};
	let (status, body) = reader.get("/api/v1/closers?brand=aquafix").await;
	assert_eq!(status, StatusCode::OK, "{body}");
	let share = |n: u64, of: u64| json!({"n": n, "of": of, "percent": null, "small_sample": true});
	assert_eq!(
		body["closers"],
		json!([
			{"user": ana, "name": "Ana", "leads": 2, "first_contact": {"median_s": 30, "p90_s": 90},
			 "under_60s": share(1, 2), "quoted": share(1, 2), "won": share(1, 2)},
			{"user": bo, "name": null, "leads": 1, "first_contact": {"median_s": 20, "p90_s": 20},
			 "under_60s": share(1, 1), "quoted": share(0, 1), "won": share(0, 1)},
		]),
		"the first contact counts, whoever moved the lead on; a lead nobody contacted is nobody's"
	);
	assert_eq!(reader.get("/api/v1/closers?gmb=99").await.1["closers"], json!([]), "royat is no GMB 99's");
	let worker = Client {
		who: As::user([sa_auth::Work::Read.as_str()].into_iter().collect()),
		..reader
	};
	assert_eq!(worker.get("/api/v1/closers").await.0, StatusCode::FORBIDDEN);
}
