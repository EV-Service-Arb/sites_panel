//! Routing's reads and its projection: the matured assignments a calendar's records count (from
//! `leads` and `payments`), and `routing_picks`, a row per `booking.assigned` carrying the panel's
//! why — filled as it is journaled, and again by the rebuild.

use eyre::WrapErr;
use jiff::Timestamp;
use panel_core::{
	booking::BookingStatus,
	lead::Recorded,
	routing::{Mode, PostalCode, Why},
};
use sqlx::{SqliteConnection, types::Json};

use super::{from_db, to_db};

type CountedRow = (String, String, i64, String, i64, i64, i64, Option<String>, Option<String>);

type OutcomeRow = (
	String,
	String,
	i64,
	String,
	i64,
	Option<String>,
	i64,
	Option<i64>,
	Option<String>,
	Option<i64>,
	i64,
	i64,
	i64,
	Option<String>,
);

/// A lead a calendar's records count: its slot given to a worker, started in the window, not
/// canceled.
#[derive(Clone, Copy, Debug)]
pub struct Counted {
	pub worker: i64,
	pub status: BookingStatus,
	/// Its payments' commission and what they billed, in the calendar's currency.
	pub commission: i64,
	pub billed: i64,
	pub paid: bool,
	/// How the panel gave it to that worker; `None`: an operator did.
	pub mode: Option<Mode>,
}

/// The leads of `calendar`'s places whose slot started in `[from, to)`, given to a worker and not
/// canceled. A payment on one in another currency than `currency` is an error: a record never
/// leaves it out.
pub async fn counted(conn: &mut SqliteConnection, calendar: i64, currency: &str, from: Timestamp, to: Timestamp) -> eyre::Result<Vec<Counted>> {
	let rows: Vec<CountedRow> = sqlx::query_as(
		"SELECT l.brand_id, l.lead_id, l.booking_worker, l.booking_status, \
		 (SELECT COALESCE(sum(p.commission), 0) FROM payments p WHERE p.brand_id = l.brand_id AND p.lead_id = l.lead_id AND p.currency = $2), \
		 (SELECT COALESCE(sum(p.billed), 0) FROM payments p WHERE p.brand_id = l.brand_id AND p.lead_id = l.lead_id AND p.currency = $2), \
		 (SELECT count(*) FROM payments p WHERE p.brand_id = l.brand_id AND p.lead_id = l.lead_id), \
		 (SELECT group_concat(DISTINCT p.currency) FROM payments p WHERE p.brand_id = l.brand_id AND p.lead_id = l.lead_id AND p.currency != $2), \
		 (SELECT rp.mode FROM routing_picks rp WHERE rp.brand_id = l.brand_id AND rp.lead_id = l.lead_id AND rp.worker_id = l.booking_worker \
		  ORDER BY rp.occurred_at DESC, rp.event_id DESC LIMIT 1) \
		 FROM leads l JOIN calendar_places cp ON cp.brand_id = l.brand_id AND cp.location_id = l.location_id \
		 WHERE cp.calendar_id = $1 AND l.booking_worker IS NOT NULL AND l.booking_status IN ('booked', 'done', 'no_show') \
		 AND l.booking_start_at >= $3 AND l.booking_start_at < $4",
	)
	.bind(calendar)
	.bind(currency)
	.bind(to_db(from))
	.bind(to_db(to))
	.fetch_all(&mut *conn)
	.await
	.wrap_err("reading a calendar's counted assignments")?;
	rows.into_iter()
		.map(|(brand, lead, worker, status, commission, billed, payments, foreign, mode)| {
			if let Some(foreign) = foreign {
				eyre::bail!("lead {brand}/{lead} of calendar {calendar} has a payment in {foreign}, not the {currency} the calendar routes by: its record cannot count it");
			}
			Ok(Counted {
				worker,
				status: BookingStatus::parse(&status).wrap_err_with(|| format!("stored booking status of lead {brand}/{lead}"))?,
				commission,
				billed,
				paid: payments > 0,
				mode: mode
					.as_deref()
					.map(Mode::parse)
					.transpose()
					.wrap_err_with(|| format!("stored pick mode of lead {brand}/{lead}"))?,
			})
		})
		.collect()
}

/// Projects a `booking.assigned` carrying the panel's why. Idempotent.
pub async fn insert_pick(conn: &mut SqliteConnection, e: &Recorded, worker: i64, why: &Why) -> eyre::Result<()> {
	let lead = e.subject.lead_id.as_ref().ok_or_else(|| eyre::eyre!("a registered booking.assigned names its lead"))?;
	let p_ppm = why
		.candidates
		.iter()
		.find(|c| c.worker_id == worker)
		.ok_or_else(|| eyre::eyre!("event {}: its why does not name worker {worker}, which the registry checks", e.id.raw()))?
		.p_ppm;
	sqlx::query(
		"INSERT INTO routing_picks (event_id, brand_id, lead_id, calendar_id, worker_id, mode, p_ppm, area, occurred_at, why) \
		 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) ON CONFLICT (event_id) DO NOTHING",
	)
	.bind(e.id.raw())
	.bind(e.subject.brand_id.as_str())
	.bind(lead.as_str())
	.bind(why.calendar_id)
	.bind(worker)
	.bind(why.mode.as_str())
	.bind(p_ppm)
	.bind(why.area.as_ref().map(|a| a.as_str()))
	.bind(to_db(e.occurred_at))
	.bind(Json(why))
	.execute(&mut *conn)
	.await
	.wrap_err("projecting a pick")?;
	Ok(())
}

/// One pick as `routing_picks` holds it.
#[derive(Clone, Debug)]
pub struct Made {
	pub at: Timestamp,
	pub worker: i64,
	pub why: Why,
}

/// A calendar's picks made since `from`, oldest first.
pub async fn picks(conn: &mut SqliteConnection, calendar: i64, from: Timestamp) -> eyre::Result<Vec<Made>> {
	let rows: Vec<(i64, i64, Json<Why>)> =
		sqlx::query_as("SELECT occurred_at, worker_id, why FROM routing_picks WHERE calendar_id = $1 AND occurred_at >= $2 ORDER BY occurred_at, event_id")
			.bind(calendar)
			.bind(to_db(from))
			.fetch_all(&mut *conn)
			.await
			.wrap_err("reading a calendar's picks")?;
	rows.into_iter().map(|(at, worker, Json(why))| Ok(Made { at: from_db(at)?, worker, why })).collect()
}

/// The panel's latest pick for a lead: when, whom, and why.
pub async fn pick_of(conn: &mut SqliteConnection, brand: &str, lead: &str) -> eyre::Result<Option<(Timestamp, i64, Why)>> {
	let row: Option<(i64, i64, Json<Why>)> =
		sqlx::query_as("SELECT occurred_at, worker_id, why FROM routing_picks WHERE brand_id = $1 AND lead_id = $2 ORDER BY occurred_at DESC, event_id DESC LIMIT 1")
			.bind(brand)
			.bind(lead)
			.fetch_optional(&mut *conn)
			.await
			.wrap_err("reading a lead's pick")?;
	row.map(|(at, worker, Json(why))| Ok((from_db(at)?, worker, why))).transpose()
}

/// A pick that chose a worker, and what became of its lead.
#[derive(Clone, Debug)]
pub struct Outcome {
	pub brand: String,
	pub lead: String,
	pub at: Timestamp,
	pub mode: Mode,
	pub p_ppm: u32,
	/// The lead's postal code, and how many could take it.
	pub area: Option<PostalCode>,
	pub candidates: u32,
	/// The lead's slot now, its status, and whether it is still theirs.
	pub start_at: Option<Timestamp>,
	pub status: BookingStatus,
	pub still_theirs: bool,
	/// Its payments' commission and what they billed, in the calendar's currency; whether any was recorded.
	pub commission: i64,
	pub billed: i64,
	pub paid: bool,
}

/// The picks of `calendar` that chose `worker` since `from`, newest first, each with its lead's booking now.
pub async fn outcomes(conn: &mut SqliteConnection, calendar: i64, worker: i64, currency: &str, from: Timestamp) -> eyre::Result<Vec<Outcome>> {
	let rows: Vec<OutcomeRow> = sqlx::query_as(
		"SELECT rp.brand_id, rp.lead_id, rp.occurred_at, rp.mode, rp.p_ppm, rp.area, json_array_length(rp.why, '$.candidates'), \
		 l.booking_start_at, l.booking_status, l.booking_worker, \
		 (SELECT COALESCE(sum(p.commission), 0) FROM payments p WHERE p.brand_id = rp.brand_id AND p.lead_id = rp.lead_id AND p.currency = $3), \
		 (SELECT COALESCE(sum(p.billed), 0) FROM payments p WHERE p.brand_id = rp.brand_id AND p.lead_id = rp.lead_id AND p.currency = $3), \
		 (SELECT count(*) FROM payments p WHERE p.brand_id = rp.brand_id AND p.lead_id = rp.lead_id), \
		 (SELECT group_concat(DISTINCT p.currency) FROM payments p WHERE p.brand_id = rp.brand_id AND p.lead_id = rp.lead_id AND p.currency != $3) \
		 FROM routing_picks rp JOIN leads l ON l.brand_id = rp.brand_id AND l.lead_id = rp.lead_id \
		 WHERE rp.calendar_id = $1 AND rp.worker_id = $2 AND rp.occurred_at >= $4 ORDER BY rp.occurred_at DESC, rp.event_id DESC",
	)
	.bind(calendar)
	.bind(worker)
	.bind(currency)
	.bind(to_db(from))
	.fetch_all(&mut *conn)
	.await
	.wrap_err("reading a worker's picks")?;
	rows.into_iter()
		.map(
			|(brand, lead, at, mode, p_ppm, area, candidates, start_at, status, now_worker, commission, billed, payments, foreign)| {
				if let Some(foreign) = foreign {
					eyre::bail!("lead {brand}/{lead} of calendar {calendar} has a payment in {foreign}, not the {currency} the calendar routes by");
				}
				Ok(Outcome {
					at: from_db(at)?,
					mode: Mode::parse(&mode).wrap_err_with(|| format!("stored pick mode of lead {brand}/{lead}"))?,
					p_ppm: u32::try_from(p_ppm).wrap_err("a stored chance")?,
					area: area
						.as_deref()
						.map(PostalCode::parse)
						.transpose()
						.wrap_err_with(|| format!("stored area of lead {brand}/{lead}"))?,
					candidates: u32::try_from(candidates).wrap_err("a pick's candidates fit")?,
					start_at: start_at.map(from_db).transpose()?,
					status: status
						.as_deref()
						.map(BookingStatus::parse)
						.transpose()
						.wrap_err_with(|| format!("stored booking status of lead {brand}/{lead}"))?
						.unwrap_or_default(),
					still_theirs: now_worker == Some(worker),
					commission,
					billed,
					paid: payments > 0,
					brand,
					lead,
				})
			},
		)
		.collect()
}

/// The workers operators gave slots of `calendar`'s places to since `from`, one entry per
/// assignment.
pub async fn operator_assigns(conn: &mut SqliteConnection, calendar: i64, from: Timestamp) -> eyre::Result<Vec<i64>> {
	sqlx::query_scalar(
		"SELECT be.worker_id FROM booking_events be JOIN events e ON e.id = be.event_id \
		 JOIN leads l ON l.brand_id = be.brand_id AND l.lead_id = be.lead_id \
		 JOIN calendar_places cp ON cp.brand_id = l.brand_id AND cp.location_id = l.location_id \
		 WHERE cp.calendar_id = $1 AND be.kind = 'assigned' AND e.source_kind = 'panel' AND be.occurred_at >= $2",
	)
	.bind(calendar)
	.bind(to_db(from))
	.fetch_all(&mut *conn)
	.await
	.wrap_err("reading a calendar's operators' assignments")
}
