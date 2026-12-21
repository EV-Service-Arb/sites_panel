//! Native calendars in the engine, on throwaway SQLite files: a calendar's places and workers,
//! a `native` request given its worker as it is journaled (fewest that day, then the lowest id),
//! refused off the grid, out of range, or when nobody is free — and then journaled not at all;
//! the free starts a landing reads; a slot held for its deposit until paid or lapsed; a worker's
//! own jobs; the rebuild landing on the same leads; and the migration's way down.

use std::{fs, path::PathBuf};

use jiff::{SignedDuration, Timestamp, civil::Date, tz::TimeZone};
use panel::{
	Outcome, Panel,
	calendar::{CalendarError, LiveSlots, NewCalendar, NewMember, NewWorker},
	deposit::{Payment, Settled},
	operator::{ActionError, Actor, Pii},
	place::{Expected, PlaceError},
	testing::{TestDb, batch, event, grant, panel},
};
use panel_core::{
	booking::{BookingStatus, Closed, Rejection},
	calendar::{Settings, Slots, start_at},
	ids::{LeadId, LocationId},
	place::{Editor, PlaceSettings},
	routing::{Coverage, Everywhere},
};
use sa_auth::SourceKind;
use sa_wire::ids::BrandId;
use serde_json::{Value, json};
use sqlx::{migrate::Migrator, sqlite::SqlitePoolOptions};
use uuid::Uuid;

/// The migration that brings the calendars.
const CALENDARS: i64 = 20261208090000;

const ACCEPTED: Outcome = Outcome::Accepted { unregistered: false };

/// A Monday, 09:00 in Paris.
pub(super) fn now() -> Timestamp {
	"2026-12-07T08:00:00Z".parse().unwrap()
}

pub(super) fn brand() -> BrandId {
	BrandId::parse("aquafix").unwrap()
}

fn royat() -> LocationId {
	LocationId::parse("royat").unwrap()
}

pub(super) fn editor() -> Editor {
	Editor {
		id: Uuid::from_u128(7),
		label: "ops@evinvest.ltd".into(),
	}
}

fn settings(prepay: Option<Value>) -> Settings {
	serde_json::from_value(json!({
		"duration_minutes": 60, "step_minutes": 30, "buffer_minutes": 15, "notice_minutes": 60, "horizon_days": 14, "prepay": prepay,
		"routing": {"explore_bp": 0, "window_days": 90, "maturity_days": 14, "prior_assignments": 5, "currency": "EUR"},
	}))
	.unwrap()
}

/// Tuesday in Paris, at `hh_mm`.
pub(super) fn tuesday(hh_mm: &str) -> Timestamp {
	start_at(&TimeZone::get("Europe/Paris").unwrap(), "2026-12-08".parse().unwrap(), hh_mm).unwrap()
}

/// A calendar of royat, and two workers on weekdays 09:00–18:00.
pub(super) async fn calendar(panel: &Panel, prepay: Option<Value>) -> (i64, i64, i64) {
	let c = panel
		.create_calendar(
			&editor(),
			&brand(),
			NewCalendar {
				name: "Plumbing · Clermont".into(),
				time_zone: "Europe/Paris".into(),
				settings: settings(prepay),
				places: vec![royat()],
			},
			now(),
		)
		.await
		.unwrap();
	let mut workers = Vec::new();
	for (name, email) in [("Ana", "Ana@Example.com"), ("Bo", "bo@example.com")] {
		let w = panel
			.add_worker(
				NewWorker {
					name: name.into(),
					email: email.into(),
					phone: None,
				},
				now(),
			)
			.await
			.unwrap();
		let week = NewMember {
			hours: json!([{"days": ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday"], "opens": "09:00", "closes": "18:00"}]),
			time_off: vec![],
			active: true,
			coverage: Coverage::All(Everywhere::All),
			priority_bp: 10_000,
		};
		panel.set_member(&editor(), c.calendar.id, w.id, week, None, now()).await.unwrap();
		workers.push(w.id);
	}
	(c.calendar.id, workers[0], workers[1])
}

pub(super) fn lead_ref(n: u32) -> String {
	format!("lead-{n}-0a1b2c3d")
}

/// A lead of royat and its native request for `start`, as the landing sends them.
pub(super) fn booking(n: u32, start: Timestamp) -> [Value; 2] {
	let subject = json!({"brandId": "aquafix", "locationId": "royat", "leadId": lead_ref(n)});
	let mut created = event("lead.created", now(), "site", subject.clone(), json!({"channel": "form"}));
	created["pii"] = json!({"name": "Jean Dupont", "phone": "+33612345678", "need": "fuite"});
	let requested = event(
		"booking.requested",
		now(),
		"site",
		subject,
		json!({"lead_ref": lead_ref(n), "provider": "native", "start_at": start.to_string()}),
	);
	[created, requested]
}

pub(super) async fn send(panel: &Panel, events: &[Value], at: Timestamp) -> Vec<Outcome> {
	panel
		.ingest(&grant("aquafix-site", SourceKind::Site, &["aquafix"]), &batch("aquafix-site", events), at)
		.await
		.unwrap()
		.into_iter()
		.map(|v| v.outcome)
		.collect()
}

async fn slot_of(panel: &Panel, n: u32) -> (BookingStatus, Option<i64>, Option<Timestamp>) {
	let (lead, _) = panel.lead_card(&brand(), &LeadId::parse(&lead_ref(n)).unwrap(), Pii::Withhold, now()).await.unwrap().unwrap();
	let b = lead.row.booking;
	(b.status, b.worker, b.start_at)
}

async fn starts(panel: &Panel, at: Timestamp) -> Vec<String> {
	let LiveSlots::Slots(s) = panel.slots(&brand(), &royat(), "2026-12-08".parse().unwrap(), 1, None, at).await.unwrap() else {
		panic!("royat has a calendar")
	};
	s.days[0].starts.clone()
}

async fn journaled(db: &TestDb) -> i64 {
	sqlx::query_scalar("SELECT count(*) FROM events").fetch_one(&db.pool().await).await.unwrap()
}

#[tokio::test]
async fn a_native_request_is_given_a_worker_as_it_is_journaled() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	let native = PlaceSettings::parse(&json!({"booking": {"default": "native", "providers": {}}})).unwrap();
	assert!(
		matches!(
			panel.set_place(&editor(), &brand(), &royat(), native.clone(), Expected::Any, now()).await,
			Err(PlaceError::NativeWithoutCalendar)
		),
		"no calendar, no native booking"
	);
	let (cal, ana, bo) = calendar(&panel, None).await;
	panel.set_place(&editor(), &brand(), &royat(), native, Expected::Any, now()).await.unwrap();

	assert_eq!(send(&panel, &booking(1, tuesday("10:00")), now()).await, [ACCEPTED, ACCEPTED]);
	assert_eq!(slot_of(&panel, 1).await, (BookingStatus::Booked, Some(ana), Some(tuesday("10:00"))), "both free: the lowest id");
	assert_eq!(send(&panel, &booking(2, tuesday("10:00")), now()).await, [ACCEPTED, ACCEPTED]);
	assert_eq!(slot_of(&panel, 2).await.1, Some(bo), "ana has it");
	assert!(!starts(&panel, now()).await.contains(&"10:00".to_owned()), "nobody left at 10:00");
	assert!(!starts(&panel, now()).await.contains(&"09:30".to_owned()), "09:30 would run into 10:00");
	assert!(starts(&panel, now()).await.contains(&"11:30".to_owned()), "11:15 is the buffer's end: 11:30 is free");

	let before = journaled(&db).await;
	let [created, requested] = booking(3, tuesday("10:00"));
	let got = send(&panel, &[created, requested.clone()], now()).await;
	assert_eq!(got[0], ACCEPTED);
	let Outcome::Rejected(why) = &got[1] else { panic!("{got:?}") };
	assert!(why.0.starts_with("slot_taken: "), "{why}");
	assert_eq!(journaled(&db).await, before + 1, "the lead, not the request");
	assert_eq!(slot_of(&panel, 3).await.0, BookingStatus::None);

	for (start, code) in [(tuesday("10:10"), "slot_off_grid: "), (tuesday("08:00"), "slot_taken: ")] {
		let mut again = requested.clone();
		again["id"] = json!(Uuid::now_v7().to_string());
		again["properties"]["start_at"] = json!(start.to_string());
		let got = send(&panel, &[again], now()).await;
		assert!(matches!(&got[0], Outcome::Rejected(r) if r.0.starts_with(code)), "{start}: {got:?}");
	}
	let mut soon = requested.clone();
	soon["id"] = json!(Uuid::now_v7().to_string());
	soon["properties"]["start_at"] = json!("2026-12-07T08:30:00Z");
	assert!(
		matches!(&send(&panel, &[soon], now()).await[0], Outcome::Rejected(r) if r.0.starts_with("slot_out_of_range: ")),
		"within the notice"
	);
	let mut far = requested.clone();
	far["id"] = json!(Uuid::now_v7().to_string());
	far["properties"]["start_at"] = json!("2026-12-21T09:00:00Z");
	assert!(
		matches!(&send(&panel, &[far], now()).await[0], Outcome::Rejected(r) if r.0.starts_with("slot_out_of_range: ")),
		"past the horizon"
	);

	// The fewest that day: ana has one at 10:00, bo one too; bo is given 14:00 once ana has 12:00.
	assert_eq!(send(&panel, &booking(4, tuesday("12:00")), now()).await, [ACCEPTED, ACCEPTED]);
	assert_eq!(slot_of(&panel, 4).await.1, Some(ana));
	assert_eq!(send(&panel, &booking(5, tuesday("14:00")), now()).await, [ACCEPTED, ACCEPTED]);
	assert_eq!(slot_of(&panel, 5).await.1, Some(bo), "ana has two that day");

	let [_, first] = booking(1, tuesday("10:00"));
	let resent = panel
		.ingest(&grant("aquafix-site", SourceKind::Site, &["aquafix"]), &batch("aquafix-site", &[first]), now())
		.await
		.unwrap();
	assert_eq!(
		resent[0].outcome,
		Outcome::Rejected(panel_core::Invalid::new("already_booked: the lead has a slot already")),
		"a new id for a booked lead"
	);

	let mut before = Vec::new();
	for n in 1..=5 {
		before.push(slot_of(&panel, n).await);
	}
	panel.rebuild_projections().await.unwrap();
	for n in 1..=5 {
		assert_eq!(slot_of(&panel, n).await, before[n as usize - 1], "lead {n}: the rebuild re-decides nothing");
	}

	// The operator moves lead 1 to bo at 15:00, over the buffer of bo's 14:00 (their call), not
	// at 14:30 over the 14:00 itself; ana is not given 12:00, hers already.
	let by = Actor(Uuid::from_u128(9));
	let lead1 = LeadId::parse(&lead_ref(1)).unwrap();
	assert!(
		matches!(
			panel.assign_once(by, &brand(), &lead1, bo, Some(tuesday("14:30")), now(), None).await,
			Err(panel::operator::ActionError::Conflict(panel::operator::Conflict::WorkerBusy))
		),
		"bo has 14:00"
	);
	let free = panel.free_workers(cal, &brand(), &lead1, Some(tuesday("15:00")), now()).await.unwrap();
	assert_eq!(
		free.workers.iter().map(|w| (w.worker, w.fits)).collect::<Vec<_>>(),
		[(bo, false)],
		"ana has it; bo, past a buffer"
	);
	panel.assign_once(by, &brand(), &lead1, bo, Some(tuesday("15:00")), now(), None).await.unwrap();
	assert_eq!(slot_of(&panel, 1).await, (BookingStatus::Booked, Some(bo), Some(tuesday("15:00"))));
	assert!(panel.assign_once(by, &brand(), &lead1, ana, Some(tuesday("12:00")), now(), None).await.is_err(), "ana has 12:00");

	// Ana's own jobs, once she signs in with her email verified.
	let sub = Uuid::from_u128(42);
	panel.bind_worker(sub, "ana@example.com", false).await.unwrap();
	assert!(
		panel.jobs(sub, now(), now() + SignedDuration::from_hours(72)).await.unwrap().jobs.is_empty(),
		"not verified: not her"
	);
	panel.bind_worker(sub, "ANA@example.com", true).await.unwrap();
	let jobs = panel.jobs(sub, now(), now() + SignedDuration::from_hours(72)).await.unwrap().jobs;
	assert_eq!(jobs.iter().map(|j| j.appointment.lead.lead_id.clone()).collect::<Vec<_>>(), [lead_ref(4)]);
	assert_eq!(jobs[0].appointment.pii.as_ref().unwrap()["phone"], "+33612345678", "her customer's contact");
	let lead5 = LeadId::parse(&lead_ref(5)).unwrap();
	assert!(
		matches!(panel.close_job(Actor(sub), sub, &brand(), &lead5, Closed::Done, None, now()).await, Err(ActionError::NotFound)),
		"bo's"
	);

	let appointments = panel.appointments(cal, now(), now() + SignedDuration::from_hours(72), None, Pii::Withhold).await.unwrap();
	assert_eq!(appointments.len(), 4, "every lead with a slot");
	assert!(appointments.iter().all(|a| a.pii.is_none()));

	// Royat books natively: it does not leave its calendar, nor the calendar go.
	let c = panel.calendar(cal).await.unwrap().unwrap();
	let empty = NewCalendar {
		name: c.calendar.name.clone(),
		time_zone: c.calendar.time_zone.clone(),
		settings: c.calendar.settings.clone(),
		places: vec![],
	};
	assert!(matches!(
		panel.set_calendar(&editor(), cal, empty, c.calendar.updated_at, now()).await,
		Err(CalendarError::NativeWithoutCalendar(_))
	));
	assert!(matches!(
		panel.delete_calendar(&editor(), cal, c.calendar.updated_at, now()).await,
		Err(CalendarError::NativeWithoutCalendar(_))
	));
}

#[tokio::test]
async fn a_held_slot_waits_for_its_deposit_until_it_lapses() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	calendar(&panel, Some(json!({"amount_cents": 2000, "currency": "EUR"}))).await;
	assert_eq!(send(&panel, &booking(1, tuesday("10:00")), now()).await, [ACCEPTED, ACCEPTED]);
	assert_eq!(send(&panel, &booking(2, tuesday("10:00")), now()).await, [ACCEPTED, ACCEPTED]);
	assert_eq!(slot_of(&panel, 1).await.0, BookingStatus::Held);
	assert!(!starts(&panel, now()).await.contains(&"10:00".to_owned()), "held: taken");

	assert_eq!(panel.deposit_paid(&payment(1, "evt_1"), now() + SignedDuration::from_mins(5)).await.unwrap(), Settled::Booked);
	assert_eq!(slot_of(&panel, 1).await.0, BookingStatus::Booked);

	let later = now() + SignedDuration::from_mins(16);
	assert!(starts(&panel, later).await.contains(&"10:00".to_owned()), "a lapsed hold is free to the slots at once");
	assert_eq!(panel.release_lapsed_holds(later).await.unwrap(), 1);
	assert_eq!(panel.release_lapsed_holds(later).await.unwrap(), 0, "once");
	assert_eq!(slot_of(&panel, 2).await.0, BookingStatus::Canceled);
	assert_eq!(slot_of(&panel, 1).await.0, BookingStatus::Booked, "paid in time");
}

pub(super) fn payment(n: u32, event: &str) -> Payment {
	Payment {
		event: event.into(),
		brand: brand(),
		lead: LeadId::parse(&lead_ref(n)).unwrap(),
		external_ref: format!("pi_{n}"),
		amount_cents: 2000,
		currency: "EUR".into(),
	}
}

#[tokio::test]
async fn a_deposit_paid_late_gets_its_slot_back_while_its_worker_is_free_else_it_is_refunded() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	let (_, ana, bo) = calendar(&panel, Some(json!({"amount_cents": 2000, "currency": "EUR"}))).await;
	for (n, at) in [(1, "10:00"), (2, "12:00"), (3, "14:00")] {
		assert_eq!(send(&panel, &booking(n, tuesday(at)), now()).await, [ACCEPTED, ACCEPTED]);
	}
	assert_eq!(slot_of(&panel, 3).await, (BookingStatus::Held, Some(ana), Some(tuesday("14:00"))));
	let later = now() + SignedDuration::from_mins(16);

	assert_eq!(
		panel.deposit_paid(&payment(1, "evt_1"), later).await.unwrap(),
		Settled::Booked,
		"lapsed, not released yet, ana free"
	);
	assert_eq!(slot_of(&panel, 1).await, (BookingStatus::Booked, Some(ana), Some(tuesday("10:00"))));
	assert_eq!(panel.release_lapsed_holds(later).await.unwrap(), 2, "2 and 3; 1 is paid");

	let paying = later + SignedDuration::from_mins(1);
	assert_eq!(panel.deposit_paid(&payment(2, "evt_2"), paying).await.unwrap(), Settled::Booked, "released, bo still free");
	assert_eq!(slot_of(&panel, 2).await, (BookingStatus::Booked, Some(bo), Some(tuesday("12:00"))));

	assert_eq!(send(&panel, &booking(4, tuesday("14:00")), later).await, [ACCEPTED, ACCEPTED]);
	assert_eq!(slot_of(&panel, 4).await.1, Some(ana), "3's slot went to another visitor");
	let Settled::Refund { key } = panel.deposit_paid(&payment(3, "evt_3"), paying).await.unwrap() else {
		panic!("ana is busy at 14:00")
	};
	assert_eq!(slot_of(&panel, 3).await.0, BookingStatus::Canceled);
	assert_eq!(
		panel.deposit_paid(&payment(3, "evt_3"), paying).await.unwrap(),
		Settled::Refund { key },
		"a redelivery asks the refund again"
	);
	assert_eq!(panel.deposit_paid(&payment(1, "evt_1"), paying).await.unwrap(), Settled::Duplicate);

	assert!(
		matches!(panel.deposit_paid(&payment(1, "evt_1b"), paying).await.unwrap(), Settled::Refund { .. }),
		"booked already"
	);
	assert_eq!(slot_of(&panel, 1).await.0, BookingStatus::Booked);

	let by = Actor(Uuid::from_u128(9));
	assert_eq!(send(&panel, &booking(5, tuesday("16:00")), later).await, [ACCEPTED, ACCEPTED]);
	panel
		.close_booking_once(by, &brand(), &LeadId::parse(&lead_ref(5)).unwrap(), Closed::Canceled, later + SignedDuration::from_secs(30), None)
		.await
		.unwrap();
	assert_eq!(slot_of(&panel, 5).await.0, BookingStatus::Canceled);
	assert!(
		matches!(panel.deposit_paid(&payment(5, "evt_5"), paying).await.unwrap(), Settled::Refund { .. }),
		"an operator canceled it"
	);
	assert_eq!(slot_of(&panel, 5).await.0, BookingStatus::Canceled);

	let mut before = Vec::new();
	for n in 1..=5 {
		before.push(slot_of(&panel, n).await);
	}
	panel.rebuild_projections().await.unwrap();
	for n in 1..=5 {
		assert_eq!(slot_of(&panel, n).await, before[n as usize - 1], "lead {n}: the rebuild re-decides nothing");
	}
	let refunded: i64 = sqlx::query_scalar("SELECT count(*) FROM events WHERE type = 'booking.refunded'")
		.fetch_one(&db.pool().await)
		.await
		.unwrap();
	assert_eq!(refunded, 3);

	panel.fan_out(paying).await.unwrap();
	let told: Vec<String> = panel
		.notifications(0, 100)
		.await
		.unwrap()
		.into_iter()
		.map(|n| n.text[sa_alerts::Locale::En].text.clone())
		.collect();
	assert_eq!(told.iter().filter(|t| t.starts_with("Deposit of 20 EUR refunded")).count(), 3, "{told:#?}");
}

#[tokio::test]
async fn the_start_at_vectors() {
	let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../contracts/vectors/booking/start-at.json");
	let cases: Vec<Value> = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
	assert!(!cases.is_empty());
	for c in cases {
		let tz = TimeZone::get(c["time_zone"].as_str().unwrap()).unwrap();
		let date: Date = c["date"].as_str().unwrap().parse().unwrap();
		let got = start_at(&tz, date, c["time"].as_str().unwrap()).map(|t| t.to_string());
		assert_eq!(got.as_deref(), c["start_at"].as_str(), "{c}");
	}
}

#[test]
fn the_slots_and_rejection_vectors() {
	let read = |name: &str| -> Vec<Value> {
		let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../contracts/vectors/booking").join(name);
		serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
	};
	for c in read("slots.json") {
		if c["slots"].is_null() {
			continue;
		}
		let served: Slots = serde_json::from_value(c["answer"].clone()).unwrap_or_else(|e| panic!("{}: {e}", c["what"]));
		assert_eq!(serde_json::to_value(served).unwrap(), c["slots"], "{}: what the panel serves is what a site takes", c["what"]);
	}
	assert!(serde_json::from_value::<Slots>(json!({})).is_err(), "no calendar is no Slots");
	for c in read("rejections.json") {
		if let Some(code) = c["code"].as_str() {
			assert_eq!(Rejection::parse(code).unwrap().reason().0, c["reason"].as_str().unwrap());
		}
	}
}

#[tokio::test]
async fn the_calendars_go_back_down_while_nothing_native_is_journaled() {
	let db = TestDb::create().await;
	let migrations = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("migrations");
	let migrator = Migrator::new(migrations.as_path()).await.unwrap();
	let panel = panel(&db).await;
	let manual = event(
		"booking.requested",
		now(),
		"site",
		json!({"brandId": "aquafix", "locationId": "royat", "leadId": lead_ref(1)}),
		json!({"lead_ref": lead_ref(1), "provider": "manual"}),
	);
	let [created, _] = booking(1, tuesday("10:00"));
	assert_eq!(send(&panel, &[created, manual], now()).await, [ACCEPTED, ACCEPTED]);
	let pool = SqlitePoolOptions::new().max_connections(1).connect_with(panel::store::options(db.path())).await.unwrap();
	let leads = || async {
		sqlx::query_as::<_, (String, Option<String>)>("SELECT lead_id, booking_status FROM leads")
			.fetch_all(&pool)
			.await
			.unwrap()
	};
	let before = leads().await;
	migrator.undo(&pool, CALENDARS - 1).await.unwrap();
	assert_eq!(leads().await, before);
	migrator.run(&pool).await.unwrap();
	assert_eq!(leads().await, before);
	drop(pool);

	calendar(&panel, None).await;
	assert_eq!(send(&panel, &booking(2, tuesday("10:00")), now()).await, [ACCEPTED, ACCEPTED]);
	let pool = SqlitePoolOptions::new().max_connections(1).connect_with(panel::store::options(db.path())).await.unwrap();
	assert!(migrator.undo(&pool, CALENDARS - 1).await.is_err(), "a native booking does not go back");
}
