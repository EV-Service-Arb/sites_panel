//! A job as its worker reports it, on throwaway SQLite files and a photo directory: on the way,
//! on site, the evidence a done job and a no-show need, the payment at the worker's agreed share,
//! an operator's call on a no-show and on a hold; each folded the same after a rebuild.

use std::sync::Mutex;

use jiff::SignedDuration;
use panel::{
	Outcome, Panel,
	deposit::Refunder,
	job::{LocalPhotos, PhotoError},
	operator::{ActionError, Actor, Conflict, Pii},
	testing::{TestDb, batch, grant, panel},
};
use panel_core::{
	booking::{BookingState, BookingStatus, Closed, NoShowDecision, PhotoRole, Step},
	fact::PaymentMethod,
	ids::LeadId,
	notify::Locale,
};
use sa_alerts::Rule;
use sa_auth::SourceKind;
use serde_json::json;
use uuid::Uuid;

use super::calendar::{booking, brand, calendar, editor, lead_ref, now, payment, send, tuesday};

const ACCEPTED: Outcome = Outcome::Accepted { unregistered: false };

/// Ana, signed in: the worker the first request of a fresh calendar goes to.
const ANA: Uuid = Uuid::from_u128(42);
const BO: Uuid = Uuid::from_u128(43);

fn lead(n: u32) -> LeadId {
	LeadId::parse(&lead_ref(n)).unwrap()
}

async fn booking_of(panel: &Panel, n: u32) -> BookingState {
	panel.lead_card(&brand(), &lead(n), Pii::Withhold, now()).await.unwrap().unwrap().0.row.booking
}

/// A photo as a phone takes it: a JPEG carrying EXIF (its GPS among it) and a comment.
fn photo() -> Vec<u8> {
	let mut j = vec![0xff, 0xd8];
	j.extend([0xff, 0xe1, 0x00, 0x11]);
	j.extend(b"Exif\0\0GPS-48.85");
	j.extend([0xff, 0xfe, 0x00, 0x06]);
	j.extend(b"note");
	j.extend([0xff, 0xdb, 0x00, 0x04, 0x00, 0x01]);
	j.extend([0xff, 0xda, 0x00, 0x04, 0x01, 0x02, 0x10, 0x20, 0x30]);
	j.extend([0xff, 0xd9]);
	j
}

fn photos() -> (tempdir::Dir, LocalPhotos) {
	let dir = tempdir::Dir::new();
	let store = LocalPhotos::try_new(dir.path()).unwrap();
	(dir, store)
}

/// A temporary directory, removed when dropped.
mod tempdir {
	use std::path::{Path, PathBuf};

	pub struct Dir(PathBuf);
	impl Dir {
		pub fn new() -> Self {
			let p = std::env::temp_dir().join(format!("panel_photos_{}", uuid::Uuid::now_v7().simple()));
			std::fs::create_dir_all(&p).unwrap();
			Self(p)
		}

		pub fn path(&self) -> &Path {
			&self.0
		}
	}
	impl Drop for Dir {
		fn drop(&mut self) {
			std::fs::remove_dir_all(&self.0).unwrap();
		}
	}
}

/// Stripe as the engine asks it: each refund it was asked, under its key.
#[derive(Default)]
struct Refunds(Mutex<Vec<(String, Uuid)>>);
impl Refunder for Refunds {
	async fn refund(&self, payment_intent: &str, key: Uuid) -> eyre::Result<()> {
		self.0.lock().unwrap().push((payment_intent.to_owned(), key));
		Ok(())
	}
}

async fn share(panel: &Panel, calendar: i64, worker: i64, commission_bp: Option<u32>) {
	let c = panel.calendar(calendar).await.unwrap().unwrap();
	let m = c.members.iter().find(|m| m.member.worker == worker).unwrap();
	panel.set_commission(&editor(), calendar, worker, commission_bp, m.member.updated_at, now()).await.unwrap();
}

#[tokio::test]
async fn a_worker_takes_a_job_from_the_way_to_paid() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	let (dir, store) = photos();
	let (cal, ana, _) = calendar(&panel, None).await;
	assert_eq!(send(&panel, &booking(1, tuesday("10:00")), now()).await, [ACCEPTED, ACCEPTED]);
	assert_eq!(booking_of(&panel, 1).await.worker, Some(ana));
	panel.bind_worker(ANA, "ana@example.com", true).await.unwrap();
	panel.bind_worker(BO, "bo@example.com", true).await.unwrap();
	let (by, bo) = (Actor(ANA), Actor(BO));

	assert!(
		matches!(panel.progress_job(bo, BO, &brand(), &lead(1), Step::OnTheWay, Some(15), now()).await, Err(ActionError::NotFound)),
		"ana's job"
	);
	let start = tuesday("10:00");
	let left = start - SignedDuration::from_mins(20);
	panel.progress_job(by, ANA, &brand(), &lead(1), Step::OnTheWay, Some(15), left).await.unwrap();
	let b = booking_of(&panel, 1).await;
	let p = b.progress.unwrap();
	assert_eq!((p.step, p.eta_at), (Step::OnTheWay, Some(left + SignedDuration::from_mins(15))));
	assert!(!b.late(start + SignedDuration::from_mins(9)), "within the grace");
	assert!(b.late(start + SignedDuration::from_mins(10)), "ten minutes past, not there");
	assert!(panel.progress_job(by, ANA, &brand(), &lead(1), Step::OnTheWay, None, left).await.is_err(), "on the way says when");
	panel.called_job(by, ANA, &brand(), &lead(1), left).await.unwrap();

	assert!(
		matches!(
			panel.close_job(by, ANA, &brand(), &lead(1), Closed::Done, None, start).await,
			Err(ActionError::Conflict(Conflict::PhotoRequired))
		),
		"a done job shows the work"
	);
	panel.progress_job(by, ANA, &brand(), &lead(1), Step::OnSite, None, start).await.unwrap();
	assert!(!booking_of(&panel, 1).await.late(start + SignedDuration::from_hours(1)), "on site is not late");
	assert!(
		panel.add_photo(&store, by, ANA, &brand(), &lead(1), PhotoRole::Work, b"not a jpeg", start).await.is_err(),
		"a JPEG only"
	);
	let id = panel.add_photo(&store, by, ANA, &brand(), &lead(1), PhotoRole::Work, &photo(), start).await.unwrap();
	let stored: Vec<Vec<u8>> = std::fs::read_dir(dir.path()).unwrap().map(|f| std::fs::read(f.unwrap().path()).unwrap()).collect();
	assert_eq!(stored.len(), 1);
	assert!(!stored[0].windows(4).any(|w| w == b"Exif"), "sealed at rest");
	assert!(!stored[0].starts_with(&[0xff, 0xd8]), "sealed at rest");
	let back = panel.photo(&store, &brand(), &lead(1), id, Some(ANA)).await.unwrap();
	assert!(back.starts_with(&[0xff, 0xd8]));
	assert!(back.ends_with(&[0xff, 0xd9]));
	assert!(!back.windows(4).any(|w| w == b"Exif" || w == b"note"), "no EXIF, no comment");
	assert!(matches!(panel.photo(&store, &brand(), &lead(1), id, Some(BO)).await, Err(PhotoError::NotFound)), "not bo's job");
	assert!(panel.photo(&store, &brand(), &lead(1), id, None).await.is_ok(), "an operator's read");

	panel
		.close_job(
			by,
			ANA,
			&brand(),
			&lead(1),
			Closed::Done,
			Some("Trap cleared, seal replaced".into()),
			start + SignedDuration::from_mins(50),
		)
		.await
		.unwrap();
	assert_eq!(booking_of(&panel, 1).await.status, BookingStatus::Done);

	let paid = start + SignedDuration::from_mins(52);
	assert!(
		matches!(
			panel.job_payment(by, ANA, &brand(), &lead(1), 11_000, "EUR", PaymentMethod::Card, paid).await,
			Err(ActionError::Conflict(Conflict::CommissionUnsaid))
		),
		"no share agreed: no commission to say"
	);
	share(&panel, cal, ana, Some(2_500)).await;
	panel.job_payment(by, ANA, &brand(), &lead(1), 11_000, "EUR", PaymentMethod::Card, paid).await.unwrap();
	let row: (i64, i64, String) = sqlx::query_as("SELECT billed, commission, method FROM payments").fetch_one(&db.pool().await).await.unwrap();
	assert_eq!(row, (11_000, 2_750, "card".into()));
	let (card, _) = panel.lead_card(&brand(), &lead(1), Pii::Withhold, now()).await.unwrap().unwrap();
	assert_eq!(card.row.stage.as_str(), "paid");

	let before = booking_of(&panel, 1).await;
	panel.rebuild_projections().await.unwrap();
	assert_eq!(booking_of(&panel, 1).await, before, "the rebuild lands on the same");
}

#[tokio::test]
async fn a_no_show_waits_for_the_operators_call_on_its_deposit() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	let (dir, store) = photos();
	let (_, ana, _) = calendar(&panel, Some(json!({"amount_cents": 2000, "currency": "EUR"}))).await;
	assert_eq!(send(&panel, &booking(1, tuesday("10:00")), now()).await, [ACCEPTED, ACCEPTED]);
	assert_eq!(send(&panel, &booking(2, tuesday("10:00")), now()).await, [ACCEPTED, ACCEPTED]);
	for n in [1, 2] {
		panel.deposit_paid(&payment(n, &format!("evt_{n}")), now() + SignedDuration::from_mins(5)).await.unwrap();
		assert_eq!(booking_of(&panel, n).await.deposit.unwrap().external_ref, format!("pi_{n}"));
	}
	panel.bind_worker(ANA, "ana@example.com", true).await.unwrap();
	panel.bind_worker(BO, "bo@example.com", true).await.unwrap();
	let start = tuesday("10:00");
	for (sub, n) in [(ANA, 1), (BO, 2)] {
		let by = Actor(sub);
		assert!(
			matches!(
				panel.close_job(by, sub, &brand(), &lead(n), Closed::NoShow, None, start).await,
				Err(ActionError::Conflict(Conflict::NotArrived))
			),
			"a no-show is told from the door"
		);
		panel.progress_job(by, sub, &brand(), &lead(n), Step::OnSite, None, start).await.unwrap();
		assert!(matches!(
			panel.close_job(by, sub, &brand(), &lead(n), Closed::NoShow, None, start).await,
			Err(ActionError::Conflict(Conflict::PhotoRequired))
		));
		panel.add_photo(&store, by, sub, &brand(), &lead(n), PhotoRole::Door, &photo(), start).await.unwrap();
		panel
			.close_job(
				by,
				sub,
				&brand(),
				&lead(n),
				Closed::NoShow,
				Some("Intercom not answering".into()),
				start + SignedDuration::from_mins(12),
			)
			.await
			.unwrap();
	}

	let op = Actor(Uuid::from_u128(9));
	let refunds = Refunds::default();
	let at = start + SignedDuration::from_mins(30);
	let first = panel.refund_no_show_once(&refunds, op, &brand(), &lead(1), "k1", at).await.unwrap();
	let again = panel.refund_no_show_once(&refunds, op, &brand(), &lead(1), "k1", at).await.unwrap();
	assert!(again.replayed);
	assert!(again.value == first.value);
	assert_eq!(refunds.0.lock().unwrap().iter().map(|(p, _)| p.as_str()).collect::<Vec<_>>(), ["pi_1"], "refunded once");
	let b = booking_of(&panel, 1).await;
	assert_eq!((b.status, b.no_show_decision, b.deposit), (BookingStatus::NoShow, Some(NoShowDecision::Refund), None));
	assert!(
		matches!(
			panel.close_no_show_once(op, &brand(), &lead(1), "k2", at).await,
			Err(ActionError::Conflict(Conflict::AlreadyDecided))
		),
		"decided once"
	);

	panel.close_no_show_once(op, &brand(), &lead(2), "k3", at).await.unwrap();
	let b = booking_of(&panel, 2).await;
	assert_eq!((b.no_show_decision, b.deposit.is_some()), (Some(NoShowDecision::Close), true), "kept");

	// A rebook is a new slot for the no-show: its deposit goes with it.
	panel.assign_once(op, &brand(), &lead(2), ana, Some(tuesday("15:00")), at, None).await.unwrap();
	let b = booking_of(&panel, 2).await;
	assert_eq!(
		(b.status, b.worker, b.no_show_decision, b.progress, b.deposit.is_some()),
		(BookingStatus::Booked, Some(ana), None, None, true)
	);

	let before = (booking_of(&panel, 1).await, booking_of(&panel, 2).await);
	panel.rebuild_projections().await.unwrap();
	assert_eq!((booking_of(&panel, 1).await, booking_of(&panel, 2).await), before);
	drop(dir);
}

#[tokio::test]
async fn an_extended_hold_lapses_at_its_new_time() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	calendar(&panel, Some(json!({"amount_cents": 2000, "currency": "EUR"}))).await;
	assert_eq!(send(&panel, &booking(1, tuesday("10:00")), now()).await, [ACCEPTED, ACCEPTED]);
	let held = booking_of(&panel, 1).await.hold_until.unwrap();
	let op = Actor(Uuid::from_u128(9));
	assert!(panel.extend_hold(op, &brand(), &lead(1), tuesday("10:00"), now()).await.is_err(), "a hold ends before its slot");
	let longer = held + SignedDuration::from_mins(30);
	panel.extend_hold(op, &brand(), &lead(1), longer, now()).await.unwrap();
	assert_eq!(panel.release_lapsed_holds(held + SignedDuration::from_mins(1)).await.unwrap(), 0, "held longer");
	assert_eq!(panel.release_lapsed_holds(longer).await.unwrap(), 1);
	assert_eq!(booking_of(&panel, 1).await.status, BookingStatus::Canceled);
	assert!(
		matches!(
			panel.extend_hold(op, &brand(), &lead(1), longer + SignedDuration::from_mins(5), longer).await,
			Err(ActionError::Conflict(Conflict::NotHeld))
		),
		"nothing held any more"
	);
}

#[tokio::test]
async fn a_photo_is_purged_after_its_retention() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	let (dir, store) = photos();
	calendar(&panel, None).await;
	assert_eq!(send(&panel, &booking(1, tuesday("10:00")), now()).await, [ACCEPTED, ACCEPTED]);
	panel.bind_worker(ANA, "ana@example.com", true).await.unwrap();
	let id = panel.add_photo(&store, Actor(ANA), ANA, &brand(), &lead(1), PhotoRole::Before, &photo(), now()).await.unwrap();
	assert_eq!(panel.purge_photos(&store, now() + SignedDuration::from_hours(24 * 119)).await.unwrap(), 0);
	assert_eq!(panel.purge_photos(&store, now() + SignedDuration::from_hours(24 * 121)).await.unwrap(), 1);
	assert!(matches!(panel.photo(&store, &brand(), &lead(1), id, Some(ANA)).await, Err(PhotoError::Gone)));
	assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0, "the object went with it");
}

#[tokio::test]
async fn a_site_writes_none_of_a_workers_word() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	calendar(&panel, None).await;
	assert_eq!(send(&panel, &booking(1, tuesday("10:00")), now()).await, [ACCEPTED, ACCEPTED]);
	let ev = json!({
		"id": Uuid::now_v7().to_string(), "schema": "sa.funnel.v1", "type": "booking.progressed", "typeVersion": 1,
		"occurredAt": now().to_string(), "source": {"kind": "site"},
		"subject": {"brandId": "aquafix", "leadId": lead_ref(1)},
		"properties": {"step": "on_site"},
	});
	let v = panel
		.ingest(&grant("aquafix-site", SourceKind::Site, &["aquafix"]), &batch("aquafix-site", &[ev]), now())
		.await
		.unwrap();
	assert!(matches!(&v[0].outcome, Outcome::Rejected(r) if r.0.contains("may not write booking.progressed")));
}

/// A job moved to another worker is told to both: the one it went to, and the one it was taken from.
#[tokio::test]
async fn a_job_moved_away_is_told_to_the_worker_who_had_it() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	let (_, ana, bo) = calendar(&panel, None).await;
	assert_eq!(send(&panel, &booking(1, tuesday("10:00")), now()).await, [ACCEPTED, ACCEPTED]);
	assert_eq!(booking_of(&panel, 1).await.worker, Some(ana));
	panel.bind_worker(ANA, "ana@example.com", true).await.unwrap();
	panel.bind_worker(BO, "bo@example.com", true).await.unwrap();
	panel.fan_out(now(), Locale::En).await.unwrap();
	panel.assign_once(Actor(Uuid::now_v7()), &brand(), &lead(1), bo, None, now(), None).await.unwrap();
	panel.fan_out(now(), Locale::En).await.unwrap();
	let told: Vec<(Option<Uuid>, String)> = panel
		.notifications(0, 100)
		.await
		.unwrap()
		.into_iter()
		.filter(|n| n.rule == Rule::Job)
		.map(|n| (n.person, n.text.text.lines().next().unwrap().to_owned()))
		.collect();
	let slot = "2026-12-08 10:00 (Paris)";
	assert_eq!(
		told,
		[
			(Some(ANA), format!("New job: {slot}")),
			(Some(BO), format!("New job: {slot}")),
			(Some(ANA), format!("Job taken from you: {slot}")),
		]
	);
}

#[tokio::test]
async fn the_operators_are_told_of_a_late_worker_and_of_a_no_show_once() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	let (dir, store) = photos();
	calendar(&panel, Some(json!({"amount_cents": 2000, "currency": "EUR"}))).await;
	for n in [1, 2] {
		assert_eq!(send(&panel, &booking(n, tuesday("10:00")), now()).await, [ACCEPTED, ACCEPTED]);
		panel.deposit_paid(&payment(n, &format!("evt_{n}")), now() + SignedDuration::from_mins(5)).await.unwrap();
	}
	panel.bind_worker(ANA, "ana@example.com", true).await.unwrap();
	panel.bind_worker(BO, "bo@example.com", true).await.unwrap();
	let start = tuesday("10:00");
	panel
		.progress_job(Actor(ANA), ANA, &brand(), &lead(1), Step::OnTheWay, Some(20), start - SignedDuration::from_mins(5))
		.await
		.unwrap();
	panel.progress_job(Actor(BO), BO, &brand(), &lead(2), Step::OnSite, None, start).await.unwrap();
	panel.add_photo(&store, Actor(BO), BO, &brand(), &lead(2), PhotoRole::Door, &photo(), start).await.unwrap();
	panel
		.close_job(Actor(BO), BO, &brand(), &lead(2), Closed::NoShow, None, start + SignedDuration::from_mins(12))
		.await
		.unwrap();

	let told = async |at| {
		panel.fan_out(at, Locale::En).await.unwrap();
		let notes = panel.notifications(0, 100).await.unwrap();
		notes
			.into_iter()
			.filter(|n| matches!(n.rule, Rule::JobLate | Rule::NoShow))
			.map(|n| (n.rule, n.text.text))
			.collect::<Vec<_>>()
	};
	let first = told(start + SignedDuration::from_mins(20)).await;
	assert_eq!(first.len(), 1, "ana's ETA, with its grace, is still ahead: {first:#?}");
	assert_eq!(first[0].0, Rule::NoShow);
	assert!(first[0].1.contains("Deposit: 20 EUR"), "{}", first[0].1);
	let second = told(start + SignedDuration::from_mins(25)).await;
	assert_eq!(second.len(), 2, "{second:#?}");
	assert_eq!(second[1].0, Rule::JobLate);
	assert!(second[1].1.contains("Ana"), "who is late: {}", second[1].1);
	assert_eq!(told(start + SignedDuration::from_mins(40)).await, second, "each told once");
	drop(dir);
}
