//! Routing a native request across a calendar's workers: only those covering the lead's postal
//! code; ranked by priority × measured ev; a random share drawn from the request's id; each pick
//! journaled with its why and never recomputed — and what an operator reads of it.

use std::path::PathBuf;

use jiff::{Timestamp, tz::TimeZone};
use panel::{
	Outcome, Panel,
	calendar::{CalendarError, LiveSlots, NewCalendar, NewMember, NewWorker},
	operator::{ActionError, Actor, Payment, Pii},
	place::Expected,
	store::routing::Given,
	testing::{TestDb, batch, event, grant, panel},
};
use panel_core::{
	booking::{BookingStatus, Closed, Rejection},
	calendar::{Settings, start_at},
	ids::{LeadId, LocationId},
	place::{Editor, PlaceSettings},
	routing::{Changed, Coverage, Everywhere, Excluded, Mode, PostalCode, Setting},
};
use sa_auth::SourceKind;
use sa_wire::ids::BrandId;
use serde_json::{Value, json};
use sqlx::{migrate::Migrator, sqlite::SqlitePoolOptions};
use uuid::Uuid;

/// The migration that brings routing.
const ROUTING: i64 = 20261221090000;

const ACCEPTED: Outcome = Outcome::Accepted { unregistered: false };

/// A Monday, 09:00 in Paris.
fn now() -> Timestamp {
	"2026-12-07T08:00:00Z".parse().unwrap()
}

/// Five weeks before: a Monday whose Tuesday's assignments have matured by `now`.
fn then() -> Timestamp {
	"2026-11-02T08:00:00Z".parse().unwrap()
}

fn brand() -> BrandId {
	BrandId::parse("aquafix").unwrap()
}

fn editor() -> Editor {
	Editor {
		id: Uuid::from_u128(7),
		label: "ops@evinvest.ltd".into(),
	}
}

fn by() -> Actor {
	Actor(Uuid::from_u128(9))
}

fn settings(explore_bp: u32) -> Settings {
	serde_json::from_value(json!({
		"duration_minutes": 60, "step_minutes": 30, "buffer_minutes": 15, "notice_minutes": 60, "horizon_days": 14, "prepay": null,
		"routing": {"explore_bp": explore_bp, "window_days": 90, "maturity_days": 14, "prior_assignments": 5, "currency": "EUR"},
	}))
	.unwrap()
}

/// The Tuesday after `week`'s Monday, at `hh_mm` in Paris.
fn tuesday(week: Timestamp, hh_mm: &str) -> Timestamp {
	let day = week.to_zoned(TimeZone::get("Europe/Paris").unwrap()).date().tomorrow().unwrap();
	start_at(&TimeZone::get("Europe/Paris").unwrap(), day, hh_mm).unwrap()
}

fn member(coverage: Value, priority_bp: u32) -> NewMember {
	NewMember {
		hours: json!([{"days": ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday"], "opens": "09:00", "closes": "18:00"}]),
		time_off: vec![],
		active: true,
		coverage: serde_json::from_value(coverage).unwrap(),
		priority_bp,
	}
}

/// A native calendar of royat and its workers, each with their coverage, by ascending id.
async fn calendar(panel: &Panel, explore_bp: u32, coverages: &[Value]) -> (i64, Vec<i64>) {
	let c = panel
		.create_calendar(
			&editor(),
			&brand(),
			NewCalendar {
				name: "Plumbing · Clermont".into(),
				time_zone: "Europe/Paris".into(),
				settings: settings(explore_bp),
				places: vec![LocationId::parse("royat").unwrap()],
			},
			then(),
		)
		.await
		.unwrap();
	let mut workers = Vec::new();
	for (i, coverage) in coverages.iter().enumerate() {
		let w = panel
			.add_worker(
				NewWorker {
					name: format!("W{i}"),
					email: format!("w{i}@example.com"),
					phone: None,
				},
				then(),
			)
			.await
			.unwrap();
		panel.set_member(&editor(), c.calendar.id, w.id, member(coverage.clone(), 10_000), None, then()).await.unwrap();
		workers.push(w.id);
	}
	let native = PlaceSettings::parse(&json!({"booking": {"default": "native", "providers": {}}})).unwrap();
	panel
		.set_place(&editor(), &brand(), &LocationId::parse("royat").unwrap(), native, Expected::Any, then())
		.await
		.unwrap();
	(c.calendar.id, workers)
}

fn lead_ref(n: u32) -> String {
	format!("lead-{n}-0a1b2c3d")
}

fn lead(n: u32) -> LeadId {
	LeadId::parse(&lead_ref(n)).unwrap()
}

/// A lead of royat from `postal_code` and its native request for `start`, as the landing sends them at `at`.
async fn request(panel: &Panel, n: u32, postal_code: Option<&str>, start: Timestamp, at: Timestamp) -> Outcome {
	let subject = json!({"brandId": "aquafix", "locationId": "royat", "leadId": lead_ref(n)});
	let mut props = json!({"channel": "form"});
	if let Some(code) = postal_code {
		props["postal_code"] = json!(code);
	}
	let mut created = event("lead.created", at, "site", subject.clone(), props);
	created["pii"] = json!({"name": "Jean Dupont", "phone": "+33612345678", "need": "fuite"});
	let requested = event(
		"booking.requested",
		at,
		"site",
		subject,
		json!({"lead_ref": lead_ref(n), "provider": "native", "start_at": start.to_string()}),
	);
	let got: Vec<Outcome> = panel
		.ingest(&grant("aquafix-site", SourceKind::Site, &["aquafix"]), &batch("aquafix-site", &[created, requested]), at)
		.await
		.unwrap()
		.into_iter()
		.map(|v| v.outcome)
		.collect();
	assert_eq!(got[0], ACCEPTED, "the lead");
	got[1].clone()
}

fn candidates(given: &Given) -> u32 {
	match given {
		Given::Picked { candidates, .. } => *candidates,
		other => panic!("a pick, not {other:?}"),
	}
}

async fn worker_of(panel: &Panel, n: u32) -> Option<i64> {
	let (row, _) = panel.lead_card(&brand(), &lead(n), Pii::Withhold, now()).await.unwrap().unwrap();
	assert_eq!(row.row.booking.status, BookingStatus::Booked);
	row.row.booking.worker
}

async fn picks(db: &TestDb) -> Vec<(String, i64, String, i64, Value)> {
	sqlx::query_as::<_, (String, i64, String, i64, sqlx::types::Json<Value>)>("SELECT lead_id, worker_id, mode, p_ppm, why FROM routing_picks ORDER BY lead_id")
		.fetch_all(&db.pool().await)
		.await
		.unwrap()
		.into_iter()
		.map(|(l, w, m, p, why)| (l, w, m, p, why.0))
		.collect()
}

fn refused(o: &Outcome, code: Rejection) -> bool {
	matches!(o, Outcome::Rejected(r) if r.0.starts_with(&format!("{}: ", code.as_str())))
}

#[tokio::test]
async fn a_request_goes_only_to_the_workers_covering_its_area() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	let (cal, w) = calendar(&panel, 0, &[json!(["63000"]), json!("all"), json!(["63100", "63000"])]).await;
	let (ana, bo, cy) = (w[0], w[1], w[2]);
	let tuesday_date = "2026-12-08".parse().unwrap();
	let at = |h| tuesday(now(), h);

	assert_eq!(request(&panel, 1, Some("63000"), at("10:00"), now()).await, ACCEPTED);
	assert_eq!(worker_of(&panel, 1).await, Some(ana), "everyone covers it, nobody has a record: the lowest id");
	assert_eq!(request(&panel, 2, Some("63100"), at("10:00"), now()).await, ACCEPTED);
	assert_eq!(worker_of(&panel, 2).await, Some(bo), "ana does not cover 63100");
	let why = &picks(&db).await[1].4;
	assert_eq!(why["excluded"], json!([{"worker_id": ana, "why": "not_covering"}]), "{why}");
	assert_eq!(why["area"], json!("63100"));

	assert!(
		refused(&request(&panel, 3, None, at("10:00"), now()).await, Rejection::SlotTaken),
		"no postal code: only bo, who covers all, and bo has 10:00"
	);
	assert_eq!(request(&panel, 4, Some("75001"), at("12:00"), now()).await, ACCEPTED);
	assert_eq!(worker_of(&panel, 4).await, Some(bo), "only bo covers all");

	let LiveSlots::Slots(s) = panel
		.slots(&brand(), &LocationId::parse("royat").unwrap(), tuesday_date, 1, Some(&PostalCode::parse("75001").unwrap()), now())
		.await
		.unwrap()
	else {
		panic!("royat has a calendar")
	};
	assert_eq!(s.covered, Some(true));
	assert!(!s.days[0].starts.contains(&"12:00".to_owned()), "bo, the one covering 75001, has 12:00");
	let LiveSlots::Slots(s) = panel.slots(&brand(), &LocationId::parse("royat").unwrap(), tuesday_date, 1, None, now()).await.unwrap() else {
		panic!("royat has a calendar")
	};
	assert_eq!(s.covered, None, "nothing asked, nothing said");

	let mut off = member(json!("all"), 10_000);
	off.active = false;
	let view = panel.calendar(cal).await.unwrap().unwrap();
	let expected = view.members.iter().find(|m| m.member.worker == bo).unwrap().member.updated_at;
	panel.set_member(&editor(), cal, bo, off, Some(expected), now()).await.unwrap();
	assert!(
		refused(&request(&panel, 5, Some("75001"), at("14:00"), now()).await, Rejection::AreaNotCovered),
		"nobody active covers 75001"
	);
	let LiveSlots::Slots(s) = panel
		.slots(&brand(), &LocationId::parse("royat").unwrap(), tuesday_date, 1, Some(&PostalCode::parse("75001").unwrap()), now())
		.await
		.unwrap()
	else {
		panic!("royat has a calendar")
	};
	assert_eq!((s.covered, s.days[0].starts.is_empty()), (Some(false), true));
	assert_eq!(request(&panel, 6, Some("63000"), at("14:00"), now()).await, ACCEPTED);
	let why = &picks(&db).await.last().unwrap().4.clone();
	assert_eq!(why["excluded"], json!([{"worker_id": bo, "why": Excluded::Inactive.as_str()}]), "{why}");
	let ranked: Vec<i64> = why["candidates"].as_array().unwrap().iter().map(|c| c["worker_id"].as_i64().unwrap()).collect();
	assert_eq!(ranked, [cy, ana], "ana and cy both cover 63000, equal but for ana's 10:00 that day");

	let before = picks(&db).await;
	panel.rebuild_projections().await.unwrap();
	assert_eq!(picks(&db).await, before, "the rebuild re-decides nothing");
	let appointments = panel.appointments(cal, at("00:00"), at("23:30"), None, Pii::Withhold).await.unwrap();
	assert!(appointments.iter().all(|a| a.pick.as_ref().is_some_and(|p| p.why.mode == Mode::Exploit)), "each carries its pick");
}

#[tokio::test]
async fn the_score_is_the_operators_priority_times_the_measured_ev() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	let (cal, w) = calendar(&panel, 0, &[json!("all"), json!("all")]).await;
	let (ana, bo) = (w[0], w[1]);
	// Five weeks ago: ana one job unpaid, bo one with a 50 € commission.
	assert_eq!(request(&panel, 1, Some("63000"), tuesday(then(), "10:00"), then()).await, ACCEPTED);
	assert_eq!(request(&panel, 2, Some("63000"), tuesday(then(), "10:00"), then()).await, ACCEPTED);
	assert_eq!((worker_of(&panel, 1).await, worker_of(&panel, 2).await), (Some(ana), Some(bo)));
	let done = tuesday(then(), "12:00");
	for n in [1, 2] {
		panel.close_booking_once(by(), &brand(), &lead(n), Closed::Done, done, None).await.unwrap();
	}
	let pay = |currency: &str| Payment {
		billed: 30_000,
		commission: 5_000,
		currency: currency.into(),
		method: None,
	};
	assert!(
		matches!(panel.record_payment(by(), &brand(), &lead(2), pay("USD"), done).await, Err(ActionError::Invalid(_))),
		"the calendar routes by EUR: a dollar would leave the record"
	);
	panel.record_payment(by(), &brand(), &lead(2), pay("EUR"), done).await.unwrap();

	assert_eq!(request(&panel, 3, Some("63000"), tuesday(now(), "10:00"), now()).await, ACCEPTED);
	assert_eq!(worker_of(&panel, 3).await, Some(bo), "bo earned more: ahead of ana's lower id");
	let s = panel.standing(cal, now()).await.unwrap();
	assert_eq!((s.total.assignments, s.total.value), (2, 5_000));
	let ranked: Vec<(i64, Option<usize>, u32, u32, u32)> = s.workers.iter().map(|w| (w.member.worker, w.rank, w.done, w.paid, w.done_unpaid)).collect();
	assert_eq!(ranked, [(bo, Some(1), 1, 1, 0), (ana, Some(2), 1, 0, 1)]);
	// ev = (v·N + k·V) / ((n + k)·N): bo (5000·2 + 5·5000)/(6·2), ana (0 + 5·5000)/(6·2), in thousandths.
	assert_eq!(s.workers[0].scored.ev_millicents, 35_000_000 / 12);
	assert_eq!(s.workers[1].scored.ev_millicents, 25_000_000 / 12);
	assert_eq!(
		(s.picks, s.workers[0].shares.received, s.workers[0].shares.implied_ppm),
		(3, 2, 2_000_000),
		"bo was certain for 2 and 3, not for 1"
	);
	assert_eq!(s.workers[0].shares.variance_ppm, 0, "certain picks: no band");
	let weeks: Vec<(String, u32)> = s.workers[0].weeks.iter().filter(|(_, w)| w.received > 0).map(|(d, w)| (d.to_string(), w.received)).collect();
	assert_eq!(weeks, [("2026-11-02".to_owned(), 1), ("2026-12-07".to_owned(), 1)], "by local week, its Monday");
	assert_eq!(s.workers[0].weeks.len(), 14, "every week of the window, the empty ones too");
	assert_eq!((s.revision.n, s.markers.len()), (1, 2), "created once; ana and bo joined");

	let view = panel.calendar(cal).await.unwrap().unwrap();
	let expected = view.members.iter().find(|m| m.member.worker == bo).unwrap().member.updated_at;
	panel.set_member(&editor(), cal, bo, member(json!("all"), 5_000), Some(expected), now()).await.unwrap();
	let p = panel.preview(cal, tuesday(now(), "14:00"), None, None, now()).await.unwrap();
	let first = &p.eligible.ranking.unwrap().scored[0];
	assert_eq!(first.worker_id, ana, "half bo's ev is below ana's");
	assert_eq!(first.p_ppm, 1_000_000, "no random share: certain");
	assert_eq!(p.refused, None);
	let markers: Vec<_> = panel.standing(cal, now()).await.unwrap().markers.iter().map(|m| (m.worker, m.changed)).collect();
	assert_eq!(markers.last(), Some(&(Some(bo), Changed::Priority)));

	let p = panel.preview(cal, tuesday(now(), "14:00"), None, Some((bo, 20_000)), now()).await.unwrap();
	let w = p.what_if.unwrap();
	assert_eq!(w.candidates[0].worker_id, bo, "at 2×, bo first again");
	assert_eq!(
		w.implied_ppm[&ana],
		(1_000_000, 1_000_000),
		"lead 1: ana alone ranked first, at any priority of bo's; lead 2 and 3 bo's"
	);
	assert_eq!(w.implied_ppm[&bo], (2_000_000, 2_000_000));
	let p = panel.preview(cal, tuesday(now(), "14:00"), None, Some((bo, 0)), now()).await.unwrap();
	assert_eq!(p.what_if.unwrap().implied_ppm[&ana], (1_000_000, 2_000_000), "bo at 0: ana first for lead 3");

	let theirs = panel.worker_picks(cal, bo, None, now()).await.unwrap();
	let outcomes: Vec<(String, BookingStatus, i64)> = theirs.picks.iter().map(|o| (o.lead.clone(), o.status, o.commission)).collect();
	assert_eq!(outcomes, [(lead_ref(3), BookingStatus::Booked, 0), (lead_ref(2), BookingStatus::Done, 5_000)], "newest first");
	assert_eq!(theirs.series.len(), 3, "a candidate of all three");
	assert_eq!(theirs.series[2].ev_millicents, 35_000_000 / 12, "lead 3 weighed bo's 50 €");
}

#[tokio::test]
async fn the_random_share_is_drawn_from_the_request_and_journaled() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	let (cal, w) = calendar(&panel, 10_000, &[json!("all"), json!("all"), json!("all")]).await;
	for n in 1..=6 {
		let start = tuesday(now(), ["09:00", "10:30", "12:00", "13:30", "15:00", "16:30"][n as usize - 1]);
		assert_eq!(request(&panel, n, None, start, now()).await, ACCEPTED);
	}
	let made = picks(&db).await;
	assert_eq!(made.len(), 6);
	for (lead, worker, mode, p_ppm, why) in &made {
		assert_eq!((mode.as_str(), *p_ppm), ("explore", 333_333), "{lead}: all random, a third each");
		let draw = why["draw"].as_u64().unwrap();
		assert_eq!(*worker, w[((draw / 10_000) % 3) as usize], "{lead}: the draw says who, by ascending id");
	}
	let s = panel.standing(cal, now()).await.unwrap();
	assert_eq!(s.workers.iter().map(|w| w.shares.received).sum::<u32>(), 6);
	assert_eq!(s.workers.iter().map(|w| w.shares.explored).sum::<u32>(), 6);
	assert_eq!(s.workers.iter().map(|w| w.shares.implied_ppm).sum::<u64>(), 6 * 999_999, "each pick implied a third to each");
	assert_eq!(s.workers[0].shares.variance_ppm, 6 * 222_222, "p(1 − p) of a third, six times");
	let month = s.exploration.last().unwrap();
	assert_eq!((month.month.to_string().as_str(), month.picks, month.explored.values().sum::<u32>()), ("2026-12-01", 6, 6));
	assert_eq!(month.given_up_millicents, 0, "nobody has a record: nothing given up");

	panel.rebuild_projections().await.unwrap();
	assert_eq!(picks(&db).await, made, "never drawn again");
}

#[tokio::test]
async fn the_migration_takes_each_calendars_currency_from_what_its_brand_says() {
	let db = TestDb::create().await;
	let migrations = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("migrations");
	let migrator = Migrator::new(migrations.as_path()).await.unwrap();
	let panel = panel(&db).await;
	let (cal, _) = calendar(&panel, 0, &[json!("all")]).await;
	let pool = SqlitePoolOptions::new().max_connections(1).connect_with(panel::store::options(db.path())).await.unwrap();
	migrator.undo(&pool, ROUTING - 1).await.unwrap();
	let err = migrator.run(&pool).await.unwrap_err().to_string();
	assert!(err.contains(&format!("calendar {cal} of brand aquafix")), "no pricing, no prepay: refused, named — {err}");
	sqlx::query("UPDATE calendars SET settings = json_set(settings, '$.prepay', json('{\"amount_cents\": 2000, \"currency\": \"CHF\"}'))")
		.execute(&pool)
		.await
		.unwrap();
	migrator.run(&pool).await.unwrap();
	drop(pool);
	let v = panel.calendar(cal).await.unwrap().unwrap();
	assert_eq!(v.calendar.settings.routing.currency, "CHF", "the prepay's");
	assert_eq!((&v.members[0].member.coverage, v.members[0].member.priority_bp), (&Coverage::All(Everywhere::All), 10_000));

	assert_eq!(request(&panel, 1, Some("63000"), tuesday(now(), "10:00"), now()).await, ACCEPTED);
	let pool = SqlitePoolOptions::new().max_connections(1).connect_with(panel::store::options(db.path())).await.unwrap();
	assert!(migrator.undo(&pool, ROUTING - 1).await.is_err(), "a postal code journaled does not go back");
}

/// A calendar's records count commissions in its routing currency: it does not change under picks
/// still in the window, and it does once they have left it.
#[tokio::test]
async fn the_routing_currency_does_not_change_under_picks_in_its_window() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	let (cal, _) = calendar(&panel, 0, &[json!("all")]).await;
	assert_eq!(request(&panel, 1, Some("63000"), tuesday(then(), "10:00"), then()).await, ACCEPTED);
	let set = async |currency: &str, now: Timestamp| {
		let c = panel.calendar(cal).await.unwrap().unwrap();
		let mut settings = serde_json::to_value(&c.calendar.settings).unwrap();
		settings["routing"]["currency"] = json!(currency);
		settings["routing"]["window_days"] = json!(90);
		let new = NewCalendar {
			name: c.calendar.name.clone(),
			time_zone: c.calendar.time_zone.clone(),
			settings: serde_json::from_value(settings).unwrap(),
			places: c.calendar.places.clone(),
		};
		panel.set_calendar(&editor(), cal, new, c.calendar.updated_at, now).await
	};
	assert!(
		matches!(set("USD", now()).await, Err(CalendarError::RoutingCurrencyInUse)),
		"lead 1's pick, 5 weeks old, is in the 90 days"
	);
	assert!(set("EUR", now()).await.is_ok(), "the same currency");
	let past = then() + jiff::SignedDuration::from_hours(24 * 91);
	assert_eq!(set("USD", past).await.unwrap().calendar.settings.routing.currency.as_str(), "USD", "the pick has left the window");
}

/// What the routing screens draw, each from the read it belongs to: the pick's chosen worker and
/// the settings it ran under, the ev's split between a worker's own record and the calendar's
/// mean, the calendar's rates beside a worker's, names for the operators who changed or moved
/// something, each change's values, and where a worker stands in each of their calendars.
#[tokio::test]
async fn the_reads_carry_what_the_screens_draw() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	let (cal, w) = calendar(&panel, 0, &[json!("all"), json!("all"), json!("all")]).await;
	let (ana, bo, cy) = (w[0], w[1], w[2]);
	panel.saw_user(editor().id, Some("Admin"), &editor().label, then()).await.unwrap();
	panel.saw_user(by().0, None, "dispatch@evinvest.ltd", then()).await.unwrap();
	assert_eq!(request(&panel, 1, Some("63000"), tuesday(then(), "10:00"), then()).await, ACCEPTED);
	assert_eq!(request(&panel, 2, Some("63100"), tuesday(then(), "10:00"), then()).await, ACCEPTED);
	assert_eq!((worker_of(&panel, 1).await, worker_of(&panel, 2).await), (Some(ana), Some(bo)));
	let done = tuesday(then(), "12:00");
	for n in [1, 2] {
		panel.close_booking_once(by(), &brand(), &lead(n), Closed::Done, done, None).await.unwrap();
	}
	let pay = Payment {
		billed: 30_000,
		commission: 5_000,
		currency: "EUR".into(),
		method: None,
	};
	panel.record_payment(by(), &brand(), &lead(2), pay, done).await.unwrap();
	assert_eq!(request(&panel, 3, Some("63000"), tuesday(now(), "10:00"), now()).await, ACCEPTED);
	assert_eq!(worker_of(&panel, 3).await, Some(bo));

	let view = panel.calendar(cal).await.unwrap().unwrap();
	let expected = |w: i64| view.members.iter().find(|m| m.member.worker == w).unwrap().member.updated_at;
	panel.set_member(&editor(), cal, bo, member(json!("all"), 8_000), Some(expected(bo)), now()).await.unwrap();
	let mut off = member(json!("all"), 10_000);
	off.active = false;
	panel.set_member(&editor(), cal, cy, off, Some(expected(cy)), now()).await.unwrap();

	let s = panel.standing(cal, now()).await.unwrap();
	assert_eq!(s.revision.by, "Admin", "the name the panel saw the editor under");
	assert_eq!(s.mean_millicents, Some(2_500_000), "5 000 cents over 2 assignments");
	let by_id = |id: i64| s.workers.iter().find(|w| w.member.worker == id).unwrap();
	assert_eq!(
		(by_id(bo).measured_millicents, by_id(bo).own_ppm),
		(Some(5_000_000), 166_666),
		"one assignment of their own against k = 5: mostly the calendar's mean"
	);
	assert_eq!((by_id(ana).measured_millicents, by_id(cy).measured_millicents, by_id(cy).own_ppm), (Some(0), None, 0));
	assert_eq!(
		s.workers.iter().map(|w| (w.member.worker, w.rank)).collect::<Vec<_>>(),
		[(cy, None), (bo, Some(1)), (ana, Some(2))],
		"cy's mean ev scores above bo's cut one and ana's, but cy is out: ranks count the active"
	);
	assert_eq!(
		(by_id(bo).billed, by_id(bo).rates.billed_per_paid, by_id(bo).rates.paid_ppm),
		(30_000, Some(30_000), Some(1_000_000))
	);
	assert_eq!((by_id(cy).rates.paid_ppm, by_id(cy).rates.no_show_ppm), (None, None), "nothing counted, no rate");
	assert_eq!(
		(s.rates.no_show_ppm, s.rates.paid_ppm, s.rates.billed_per_paid, s.done_unpaid_per_worker_milli),
		(Some(0), Some(500_000), Some(30_000), Some(500)),
		"the calendar: one of two paid, ana's done unpaid over the two who worked"
	);
	let marker = s.markers.iter().find(|m| m.changed == Changed::Priority).unwrap();
	assert_eq!(
		(marker.worker, marker.by.as_str(), &marker.from, &marker.to),
		(Some(bo), "Admin", &Some(Setting::Priority(10_000)), &Some(Setting::Priority(8_000)))
	);
	let marker = s.markers.iter().find(|m| m.changed == Changed::Active).unwrap();
	assert_eq!((&marker.from, &marker.to), (&Some(Setting::Active(true)), &Some(Setting::Active(false))));
	let joined = s.markers.iter().find(|m| m.changed == Changed::Joined).unwrap();
	assert_eq!((&joined.from, &joined.to), (&None, &None));

	let c = panel.calendar(cal).await.unwrap().unwrap();
	let mut narrower = serde_json::to_value(&c.calendar.settings).unwrap();
	narrower["routing"]["window_days"] = json!(60);
	let new = NewCalendar {
		name: c.calendar.name.clone(),
		time_zone: c.calendar.time_zone.clone(),
		settings: serde_json::from_value(narrower).unwrap(),
		places: c.calendar.places.clone(),
	};
	let later = now() + jiff::SignedDuration::from_mins(1);
	panel.set_calendar(&editor(), cal, new, c.calendar.updated_at, later).await.unwrap();
	assert_eq!(request(&panel, 4, Some("63000"), tuesday(now(), "14:00"), later).await, ACCEPTED);
	let changed = panel.standing(cal, later).await.unwrap().markers.into_iter().find(|m| m.changed == Changed::Settings).unwrap();
	let window = |s: &Option<Setting>| match s {
		Some(Setting::Routing(r)) => r.window_days,
		other => panic!("a settings marker carries the routing settings, not {other:?}"),
	};
	assert_eq!((window(&changed.from), window(&changed.to)), (90, 60));

	panel.assign_once(by(), &brand(), &lead(3), ana, None, later, None).await.unwrap();
	let appointments = panel.appointments(cal, tuesday(now(), "00:00"), tuesday(now(), "23:30"), None, Pii::Withhold).await.unwrap();
	let of = |n: u32| appointments.iter().find(|a| a.lead.lead_id == lead_ref(n)).unwrap();
	let pick = of(3).pick.as_ref().unwrap();
	assert_eq!((pick.worker, pick.revision, pick.window_days), (bo, 1, 90), "the panel chose bo under the settings as created");
	let assigned = of(3).assigned.clone().unwrap();
	assert_eq!(
		(assigned.by, assigned.by_name.as_deref()),
		(Some(by().0), Some("dispatch@evinvest.ltd")),
		"seen only acting in another's account: their email"
	);
	let pick = of(4).pick.as_ref().unwrap();
	assert_eq!((pick.revision, pick.window_days), (2, 60), "lead 4 was picked after the window changed");
	assert_eq!(of(4).assigned.clone().unwrap().by_name, None, "the panel's own pick");

	let other = panel
		.create_calendar(
			&editor(),
			&brand(),
			NewCalendar {
				name: "Débouchage · Clermont".into(),
				time_zone: "Europe/Paris".into(),
				settings: settings(0),
				places: vec![LocationId::parse("chamalieres").unwrap()],
			},
			then(),
		)
		.await
		.unwrap();
	panel.set_member(&editor(), other.calendar.id, bo, member(json!("all"), 10_000), None, now()).await.unwrap();
	let theirs = panel.worker_picks(cal, bo, None, later).await.unwrap();
	assert_eq!(theirs.joined_at, then(), "works here since they were added");
	assert_eq!(
		theirs.memberships.iter().map(|m| (m.calendar, m.rank, m.routed)).collect::<Vec<_>>(),
		[(other.calendar.id, Some(1), 1), (cal, Some(1), 2)],
		"by name, as the calendars are listed"
	);
	let picks: Vec<_> = theirs
		.picks
		.iter()
		.map(|o| (o.lead.clone(), o.area.as_ref().map(|a| a.as_str().to_owned()), candidates(&o.given), o.paid, o.billed))
		.collect();
	assert_eq!(
		picks,
		[
			(lead_ref(4), Some("63000".to_owned()), 2, false, 0),
			(lead_ref(3), Some("63000".to_owned()), 3, false, 0),
			(lead_ref(2), Some("63100".to_owned()), 2, true, 30_000)
		],
		"newest first, each with its area, how many could take it (ana had 10:00 of lead 2), and what it brought"
	);
	let measured: Vec<_> = theirs.series.iter().map(|p| p.measured_millicents).collect();
	assert_eq!(
		measured,
		[None, None, Some(5_000_000), Some(5_000_000)],
		"nothing measured until lead 2 matured; then their own 50 €"
	);
}

/// A worker's page lists every slot given them in the window and how: the panel's pick, an
/// operator's move to them (not their re-timing it), or an assignment journaled before routing.
#[tokio::test]
async fn a_workers_picks_list_every_slot_given_them_and_how() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	let (cal, w) = calendar(&panel, 0, &[json!("all"), json!("all")]).await;
	assert_eq!(request(&panel, 1, Some("63000"), tuesday(now(), "10:00"), now()).await, ACCEPTED);
	let picked = worker_of(&panel, 1).await.unwrap();
	let other = *w.iter().find(|&&x| x != picked).unwrap();
	let later = now() + jiff::SignedDuration::from_mins(1);
	panel.assign_once(by(), &brand(), &lead(1), other, None, later, None).await.unwrap();
	panel.assign_once(by(), &brand(), &lead(1), other, Some(tuesday(now(), "11:00")), later, None).await.unwrap();

	let subject = json!({"brandId": "aquafix", "locationId": "royat", "leadId": lead_ref(2)});
	let mut created = event("lead.created", then(), "site", subject.clone(), json!({"channel": "form"}));
	created["pii"] = json!({"name": "Jean Dupont", "phone": "+33612345678", "need": "fuite"});
	let start = tuesday(now(), "14:00");
	let assigned = event(
		"booking.assigned",
		then(),
		"booking",
		subject,
		json!({"workerId": other, "startAt": start.to_string(), "endAt": (start + jiff::SignedDuration::from_hours(1)).to_string()}),
	);
	for (key, kind, e) in [("aquafix-site", SourceKind::Site, created), ("native", SourceKind::Booking, assigned)] {
		let got = panel.ingest(&grant(key, kind, &["aquafix"]), &batch(key, &[e]), then()).await.unwrap();
		assert_eq!(got[0].outcome, ACCEPTED, "{key}");
	}

	let given = async |worker: i64| -> Vec<(String, Given, bool)> {
		panel
			.worker_picks(cal, worker, None, later)
			.await
			.unwrap()
			.picks
			.into_iter()
			.map(|o| (o.lead, o.given, o.still_theirs))
			.collect()
	};
	assert_eq!(
		given(other).await,
		[(lead_ref(1), Given::Operator { by: by().0, by_name: None }, true), (lead_ref(2), Given::Unrouted, true),],
		"newest first; the re-timing is no second row"
	);
	assert_eq!(
		given(picked).await,
		[(
			lead_ref(1),
			Given::Picked {
				mode: Mode::Exploit,
				p_ppm: 1_000_000,
				candidates: 2
			},
			false
		)]
	);
}
