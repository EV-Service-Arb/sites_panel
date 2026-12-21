//! The calendars: `calendars` (name, time zone, settings; deleted softly), `calendar_places` (a
//! place in one at most), `workers`, `calendar_workers` (a worker's week, time off and standing in
//! one, the areas they cover there and their priority) and `calendar_changes` (their append-only history). Writes take a transaction from
//! [`super::begin_write`], so a read of what stands and the write after it are one.

use eyre::WrapErr;
use jiff::Timestamp;
use panel_core::{
	calendar::{Busy, Settings, TimeOff},
	ids::LocationId,
	place::{OpeningHours, check_hours},
	routing::Coverage,
};
use sa_wire::ids::BrandId;
use serde_json::Value;
use sqlx::{SqliteConnection, types::Json};
use uuid::Uuid;

use super::{from_db, places::By, to_db};

type CalendarRow = (i64, String, String, String, Json<Settings>, i64, String, Option<i64>);

type MemberRow = (i64, Json<Value>, Json<Vec<TimeOff>>, bool, Json<Coverage>, u32, Option<u32>, i64);

type WorkerRow = (i64, String, String, Option<String>, bool, i64);

/// A calendar as stored.
#[derive(Clone, Debug)]
pub struct StoredCalendar {
	pub id: i64,
	pub brand: BrandId,
	pub name: String,
	pub time_zone: String,
	pub settings: Settings,
	pub places: Vec<LocationId>,
	pub updated_at: Timestamp,
	pub updated_by: String,
	pub deleted: bool,
}

/// A worker's standing in a calendar.
#[derive(Clone, Debug)]
pub struct StoredMember {
	pub worker: i64,
	pub hours: Vec<OpeningHours>,
	pub time_off: Vec<TimeOff>,
	pub active: bool,
	/// The areas they serve in it.
	pub coverage: Coverage,
	/// The operator's priority, 10 000 being 1×.
	pub priority_bp: u32,
	/// Our share of what they collect, in basis points; `None`: not agreed yet.
	pub commission_bp: Option<u32>,
	pub updated_at: Timestamp,
}

#[derive(Clone, Debug)]
pub struct StoredWorker {
	pub id: i64,
	pub name: String,
	pub email: String,
	pub phone: Option<String>,
	/// Whether a user signed in as them yet.
	pub bound: bool,
	pub updated_at: Timestamp,
}

/// One change of a calendar, as `calendar_changes` keeps it.
#[derive(Clone, Debug)]
pub struct StoredChange {
	pub id: Uuid,
	pub at: Timestamp,
	pub kind: String,
	pub worker: Option<i64>,
	pub by: String,
	pub before: Value,
	pub after: Value,
}

macro_rules! calendar_select {
	() => {
		"SELECT c.id, c.brand_id, c.name, c.time_zone, c.settings, c.updated_at, \
		 COALESCE((SELECT u.name FROM users u WHERE u.id = c.updated_by_user), c.updated_by), c.deleted_at FROM calendars c "
	};
}

pub async fn calendar(conn: &mut SqliteConnection, id: i64) -> eyre::Result<Option<StoredCalendar>> {
	let rows: Vec<CalendarRow> = sqlx::query_as(concat!(calendar_select!(), "WHERE c.id = $1"))
		.bind(id)
		.fetch_all(&mut *conn)
		.await
		.wrap_err("reading a calendar")?;
	Ok(with_places(conn, rows).await?.pop())
}

/// The calendars not deleted; with `gmbs`, those holding a place linked to one of them.
pub async fn calendars(conn: &mut SqliteConnection, gmbs: Option<&[i64]>) -> eyre::Result<Vec<StoredCalendar>> {
	let rows: Vec<CalendarRow> = sqlx::query_as(concat!(
		calendar_select!(),
		"WHERE c.deleted_at IS NULL AND ($1 IS NULL OR EXISTS (SELECT 1 FROM calendar_places cp JOIN places g \
		 ON g.brand_id = cp.brand_id AND g.location_id = cp.location_id \
		 WHERE cp.calendar_id = c.id AND g.gmb_id IN (SELECT value FROM json_each($1)))) ORDER BY c.brand_id, c.name, c.id"
	))
	.bind(gmbs.map(|g| serde_json::to_string(g).expect("a list of integers serializes")))
	.fetch_all(&mut *conn)
	.await
	.wrap_err("listing the calendars")?;
	with_places(conn, rows).await
}

/// The calendar a place is in.
pub async fn of_place(conn: &mut SqliteConnection, brand: &BrandId, slug: &str) -> eyre::Result<Option<StoredCalendar>> {
	let rows: Vec<CalendarRow> = sqlx::query_as(concat!(
		calendar_select!(),
		"JOIN calendar_places cp ON cp.calendar_id = c.id WHERE cp.brand_id = $1 AND cp.location_id = $2"
	))
	.bind(brand.as_str())
	.bind(slug)
	.fetch_all(&mut *conn)
	.await
	.wrap_err("finding a place's calendar")?;
	Ok(with_places(conn, rows).await?.pop())
}

pub async fn insert(conn: &mut SqliteConnection, brand: &BrandId, name: &str, time_zone: &str, settings: &Settings, at: Timestamp, by: By<'_>) -> eyre::Result<i64> {
	sqlx::query_scalar("INSERT INTO calendars (brand_id, name, time_zone, settings, updated_at, updated_by, updated_by_user) VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id")
		.bind(brand.as_str())
		.bind(name)
		.bind(time_zone)
		.bind(Json(settings))
		.bind(to_db(at))
		.bind(by.label)
		.bind(by.user)
		.fetch_one(&mut *conn)
		.await
		.wrap_err("adding a calendar")
}

pub async fn update(conn: &mut SqliteConnection, id: i64, name: &str, time_zone: &str, settings: &Settings, at: Timestamp, by: By<'_>) -> eyre::Result<()> {
	sqlx::query("UPDATE calendars SET name = $2, time_zone = $3, settings = $4, updated_at = $5, updated_by = $6, updated_by_user = $7 WHERE id = $1")
		.bind(id)
		.bind(name)
		.bind(time_zone)
		.bind(Json(settings))
		.bind(to_db(at))
		.bind(by.label)
		.bind(by.user)
		.execute(&mut *conn)
		.await
		.wrap_err("changing a calendar")?;
	Ok(())
}

pub async fn mark_deleted(conn: &mut SqliteConnection, id: i64, at: Timestamp, by: By<'_>) -> eyre::Result<()> {
	sqlx::query("DELETE FROM calendar_places WHERE calendar_id = $1")
		.bind(id)
		.execute(&mut *conn)
		.await
		.wrap_err("freeing a calendar's places")?;
	sqlx::query("UPDATE calendars SET deleted_at = $2, updated_at = $2, updated_by = $3, updated_by_user = $4 WHERE id = $1")
		.bind(id)
		.bind(to_db(at))
		.bind(by.label)
		.bind(by.user)
		.execute(&mut *conn)
		.await
		.wrap_err("deleting a calendar")?;
	Ok(())
}

/// Of `places`, the first another calendar holds.
pub async fn taken_place(conn: &mut SqliteConnection, id: Option<i64>, brand: &BrandId, places: &[LocationId]) -> eyre::Result<Option<LocationId>> {
	for slug in places {
		let other: Option<i64> = sqlx::query_scalar("SELECT calendar_id FROM calendar_places WHERE brand_id = $1 AND location_id = $2")
			.bind(brand.as_str())
			.bind(slug.as_str())
			.fetch_optional(&mut *conn)
			.await
			.wrap_err("looking for a place's calendar")?;
		if other.is_some_and(|o| Some(o) != id) {
			return Ok(Some(slug.clone()));
		}
	}
	Ok(None)
}

/// The calendar's places, replaced: the caller checked none is another's.
pub async fn set_places(conn: &mut SqliteConnection, id: i64, brand: &BrandId, places: &[LocationId]) -> eyre::Result<()> {
	sqlx::query("DELETE FROM calendar_places WHERE calendar_id = $1")
		.bind(id)
		.execute(&mut *conn)
		.await
		.wrap_err("clearing a calendar's places")?;
	for slug in places {
		sqlx::query("INSERT INTO calendar_places (calendar_id, brand_id, location_id) VALUES ($1, $2, $3)")
			.bind(id)
			.bind(brand.as_str())
			.bind(slug.as_str())
			.execute(&mut *conn)
			.await
			.wrap_err("putting a place in a calendar")?;
	}
	Ok(())
}

/// A calendar's workers, by worker id.
pub async fn members(conn: &mut SqliteConnection, calendar: i64) -> eyre::Result<Vec<StoredMember>> {
	let rows: Vec<MemberRow> =
		sqlx::query_as("SELECT worker_id, hours, time_off, active, coverage, priority_bp, commission_bp, updated_at FROM calendar_workers WHERE calendar_id = $1 ORDER BY worker_id")
			.bind(calendar)
			.fetch_all(&mut *conn)
			.await
			.wrap_err("reading a calendar's workers")?;
	rows.into_iter().map(member).collect()
}

pub async fn set_member(conn: &mut SqliteConnection, calendar: i64, m: &StoredMember) -> eyre::Result<()> {
	sqlx::query(
		"INSERT INTO calendar_workers (calendar_id, worker_id, hours, time_off, active, coverage, priority_bp, commission_bp, updated_at) \
		 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) \
		 ON CONFLICT (calendar_id, worker_id) DO UPDATE SET hours = EXCLUDED.hours, time_off = EXCLUDED.time_off, active = EXCLUDED.active, \
		 coverage = EXCLUDED.coverage, priority_bp = EXCLUDED.priority_bp, commission_bp = EXCLUDED.commission_bp, updated_at = EXCLUDED.updated_at",
	)
	.bind(calendar)
	.bind(m.worker)
	.bind(Json(&m.hours))
	.bind(Json(&m.time_off))
	.bind(m.active)
	.bind(Json(&m.coverage))
	.bind(m.priority_bp)
	.bind(m.commission_bp)
	.bind(to_db(m.updated_at))
	.execute(&mut *conn)
	.await
	.wrap_err("writing a calendar's worker")?;
	Ok(())
}

#[expect(clippy::too_many_arguments, reason = "a change's fields, each named at the call site")]
pub async fn insert_change(
	conn: &mut SqliteConnection,
	id: Uuid,
	calendar: i64,
	at: Timestamp,
	kind: &str,
	worker: Option<i64>,
	by: By<'_>,
	before: &Value,
	after: &Value,
) -> eyre::Result<()> {
	sqlx::query(
		"INSERT INTO calendar_changes (id, calendar_id, at, kind, worker_id, changed_by, changed_by_user, before, after) \
		 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
	)
	.bind(id)
	.bind(calendar)
	.bind(to_db(at))
	.bind(kind)
	.bind(worker)
	.bind(by.label)
	.bind(by.user)
	.bind(Json(before))
	.bind(Json(after))
	.execute(&mut *conn)
	.await
	.wrap_err("journaling a calendar's change")?;
	Ok(())
}

/// A calendar's changes, newest first.
pub async fn changes(conn: &mut SqliteConnection, calendar: i64) -> eyre::Result<Vec<StoredChange>> {
	let rows: Vec<(Uuid, i64, String, Option<i64>, String, Json<Value>, Json<Value>)> = sqlx::query_as(
		"SELECT ch.id, ch.at, ch.kind, ch.worker_id, COALESCE(u.name, ch.changed_by), ch.before, ch.after FROM calendar_changes ch \
			 LEFT JOIN users u ON u.id = ch.changed_by_user WHERE ch.calendar_id = $1 ORDER BY ch.at DESC, ch.rowid DESC",
	)
	.bind(calendar)
	.fetch_all(&mut *conn)
	.await
	.wrap_err("reading a calendar's history")?;
	rows.into_iter()
		.map(|(id, at, kind, worker, by, Json(before), Json(after))| {
			Ok(StoredChange {
				id,
				at: from_db(at)?,
				kind,
				worker,
				by,
				before,
				after,
			})
		})
		.collect()
}

/// A calendar's settings as they stood at `at`, and their revision then (1: as created).
pub async fn settings_at(conn: &mut SqliteConnection, calendar: i64, at: Timestamp) -> eyre::Result<(u32, Settings)> {
	let (n, settings): (i64, Option<Json<Settings>>) = sqlx::query_as(
		"SELECT count(*), (SELECT json_extract(after, '$.settings') FROM calendar_changes WHERE calendar_id = $1 AND kind IN ('create', 'set') AND at <= $2 \
		 ORDER BY at DESC, rowid DESC LIMIT 1) \
		 FROM calendar_changes WHERE calendar_id = $1 AND kind IN ('create', 'set') AND at <= $2",
	)
	.bind(calendar)
	.bind(to_db(at))
	.fetch_one(&mut *conn)
	.await
	.wrap_err_with(|| format!("reading calendar {calendar}'s settings as they stood"))?;
	let Json(settings) = settings.ok_or_else(|| eyre::eyre!("calendar {calendar} had no settings at {at}"))?;
	Ok((u32::try_from(n).wrap_err("a calendar's revisions fit")?, settings))
}

/// When a worker joined a calendar: its first change of them.
pub async fn joined_at(conn: &mut SqliteConnection, calendar: i64, worker: i64) -> eyre::Result<Timestamp> {
	let at: Option<i64> = sqlx::query_scalar("SELECT min(at) FROM calendar_changes WHERE calendar_id = $1 AND worker_id = $2 AND kind = 'member'")
		.bind(calendar)
		.bind(worker)
		.fetch_one(&mut *conn)
		.await
		.wrap_err("reading when a worker joined")?;
	from_db(at.ok_or_else(|| eyre::eyre!("worker {worker} of calendar {calendar} without the change that added them"))?)
}

/// Every worker; with `gmbs`, those in a calendar holding a place linked to one of them.
pub async fn workers(conn: &mut SqliteConnection, gmbs: Option<&[i64]>) -> eyre::Result<Vec<StoredWorker>> {
	let rows: Vec<WorkerRow> = sqlx::query_as(
		"SELECT id, name, email, phone, sub IS NOT NULL, updated_at FROM workers w WHERE $1 IS NULL OR EXISTS (SELECT 1 FROM calendar_workers cw \
		 JOIN calendars c ON c.id = cw.calendar_id AND c.deleted_at IS NULL JOIN calendar_places cp ON cp.calendar_id = c.id \
		 JOIN places g ON g.brand_id = cp.brand_id AND g.location_id = cp.location_id \
		 WHERE cw.worker_id = w.id AND g.gmb_id IN (SELECT value FROM json_each($1))) ORDER BY name, id",
	)
	.bind(gmbs.map(|g| serde_json::to_string(g).expect("a list of integers serializes")))
	.fetch_all(&mut *conn)
	.await
	.wrap_err("listing the workers")?;
	rows.into_iter().map(worker).collect()
}

pub async fn worker_by_id(conn: &mut SqliteConnection, id: i64) -> eyre::Result<Option<StoredWorker>> {
	let row: Option<WorkerRow> = sqlx::query_as("SELECT id, name, email, phone, sub IS NOT NULL, updated_at FROM workers WHERE id = $1")
		.bind(id)
		.fetch_optional(&mut *conn)
		.await
		.wrap_err("reading a worker")?;
	row.map(worker).transpose()
}

/// The worker a user is bound to.
pub async fn worker_by_sub(conn: &mut SqliteConnection, sub: Uuid) -> eyre::Result<Option<StoredWorker>> {
	let row: Option<WorkerRow> = sqlx::query_as("SELECT id, name, email, phone, sub IS NOT NULL, updated_at FROM workers WHERE sub = $1")
		.bind(sub)
		.fetch_optional(&mut *conn)
		.await
		.wrap_err("reading a user's worker")?;
	row.map(worker).transpose()
}

/// Whether another worker than `but` has this (lowercase) email.
pub async fn email_taken(conn: &mut SqliteConnection, email: &str, but: Option<i64>) -> eyre::Result<bool> {
	let other: Option<i64> = sqlx::query_scalar("SELECT id FROM workers WHERE email = $1")
		.bind(email)
		.fetch_optional(&mut *conn)
		.await
		.wrap_err("looking a worker up by email")?;
	Ok(other.is_some_and(|o| Some(o) != but))
}

pub async fn insert_worker(conn: &mut SqliteConnection, name: &str, email: &str, phone: Option<&str>, at: Timestamp) -> eyre::Result<i64> {
	sqlx::query_scalar("INSERT INTO workers (name, email, phone, created_at, updated_at) VALUES ($1, $2, $3, $4, $4) RETURNING id")
		.bind(name)
		.bind(email)
		.bind(phone)
		.bind(to_db(at))
		.fetch_one(&mut *conn)
		.await
		.wrap_err("adding a worker")
}

/// A worker's name and contact changed; another email than theirs unbinds them, for whoever
/// signs in with the new one.
pub async fn update_worker(conn: &mut SqliteConnection, id: i64, name: &str, email: &str, phone: Option<&str>, at: Timestamp) -> eyre::Result<()> {
	sqlx::query("UPDATE workers SET name = $2, sub = CASE WHEN email = $3 THEN sub END, email = $3, phone = $4, updated_at = $5 WHERE id = $1")
		.bind(id)
		.bind(name)
		.bind(email)
		.bind(phone)
		.bind(to_db(at))
		.execute(&mut *conn)
		.await
		.wrap_err("changing a worker")?;
	Ok(())
}

/// The worker with this email not bound yet, when `sub` is no worker yet.
pub async fn unbound(conn: &mut SqliteConnection, sub: Uuid, email: &str) -> eyre::Result<Option<i64>> {
	sqlx::query_scalar("SELECT id FROM workers WHERE email = $1 AND sub IS NULL AND NOT EXISTS (SELECT 1 FROM workers WHERE sub = $2)")
		.bind(email)
		.bind(sub)
		.fetch_optional(&mut *conn)
		.await
		.wrap_err("looking for a worker to bind")
}

/// The user a worker is bound to.
pub async fn worker_sub(conn: &mut SqliteConnection, id: i64) -> eyre::Result<Option<Uuid>> {
	let sub: Option<Option<Uuid>> = sqlx::query_scalar("SELECT sub FROM workers WHERE id = $1")
		.bind(id)
		.fetch_optional(&mut *conn)
		.await
		.wrap_err("reading a worker's user")?;
	Ok(sub.flatten())
}

/// Binds `worker` to `sub`, and moves their leads to the jobs feed's end: the feed names the sub.
pub async fn bind(conn: &mut SqliteConnection, worker: i64, sub: Uuid) -> eyre::Result<()> {
	sqlx::query("UPDATE workers SET sub = $2 WHERE id = $1 AND sub IS NULL")
		.bind(worker)
		.bind(sub)
		.execute(&mut *conn)
		.await
		.wrap_err("binding a worker")?;
	sqlx::query(
		"UPDATE leads SET job_seq = (SELECT n FROM feed_seqs WHERE feed = 'jobs') \
		 + (SELECT count(*) FROM leads p WHERE p.booking_worker = $1 AND (p.brand_id, p.lead_id) <= (leads.brand_id, leads.lead_id)) \
		 WHERE booking_worker = $1",
	)
	.bind(worker)
	.execute(&mut *conn)
	.await
	.wrap_err("moving a worker's leads to the jobs feed's end")?;
	sqlx::query("UPDATE feed_seqs SET n = n + (SELECT count(*) FROM leads WHERE booking_worker = $1) WHERE feed = 'jobs'")
		.bind(worker)
		.execute(&mut *conn)
		.await
		.wrap_err("counting the jobs feed on")?;
	Ok(())
}

/// The appointments of `workers` that reach into `[from, to)`, a lapsed hold not one, nor
/// the lead `except`'s own.
pub async fn busy(conn: &mut SqliteConnection, workers: &[i64], from: Timestamp, to: Timestamp, now: Timestamp, except: Option<(&str, &str)>) -> eyre::Result<Vec<Busy>> {
	let rows: Vec<(i64, i64, i64)> = sqlx::query_as(
		"SELECT booking_worker, booking_start_at, COALESCE(booking_end_at, booking_start_at) FROM leads \
		 WHERE booking_worker IN (SELECT value FROM json_each($1)) AND booking_start_at < $3 AND COALESCE(booking_end_at, booking_start_at) > $2 \
		 AND (booking_status IN ('booked', 'done', 'no_show') OR (booking_status = 'held' AND booking_hold_until > $4)) \
		 AND NOT (brand_id IS $5 AND lead_id IS $6)",
	)
	.bind(serde_json::to_string(workers).expect("a list of integers serializes"))
	.bind(to_db(from))
	.bind(to_db(to))
	.bind(to_db(now))
	.bind(except.map(|(b, _)| b))
	.bind(except.map(|(_, l)| l))
	.fetch_all(&mut *conn)
	.await
	.wrap_err("reading the workers' appointments")?;
	rows.into_iter()
		.map(|(worker, start, end)| {
			Ok(Busy {
				worker,
				start: from_db(start)?,
				end: from_db(end)?,
			})
		})
		.collect()
}

/// Who gave a lead's slot to its worker last: an operator (`Some` user), or the panel itself.
pub async fn last_assigned(conn: &mut SqliteConnection, brand: &str, lead: &str) -> eyre::Result<Option<crate::calendar::Assigned>> {
	let row: Option<(String, String, i64)> = sqlx::query_as(
		"SELECT e.source_kind, e.source_id, e.occurred_at FROM booking_events be JOIN events e ON e.id = be.event_id \
		 WHERE be.brand_id = $1 AND be.lead_id = $2 AND be.kind = 'assigned' AND e.status = 'registered' \
		 ORDER BY e.occurred_at DESC, e.id DESC LIMIT 1",
	)
	.bind(brand)
	.bind(lead)
	.fetch_optional(&mut *conn)
	.await
	.wrap_err("reading who gave a slot")?;
	let Some((kind, source, at)) = row else { return Ok(None) };
	let by = match kind.as_str() {
		"panel" => Some(Uuid::parse_str(&source).wrap_err("an operator's event names its user")?),
		_ => None,
	};
	let by_name = match by {
		Some(id) => super::users::name_of(conn, id).await?,
		None => None,
	};
	Ok(Some(crate::calendar::Assigned { by, by_name, at: from_db(at)? }))
}

/// The kind of the source that closed a lead's booking last (`booking.status_changed`):
/// `booking` for a hold that lapsed.
pub async fn closed_by(conn: &mut SqliteConnection, brand: &BrandId, lead: &panel_core::ids::LeadId) -> eyre::Result<Option<String>> {
	sqlx::query_scalar(
		"SELECT source_kind FROM events WHERE brand_id = $1 AND lead_id = $2 AND type = 'booking.status_changed' AND status = 'registered' \
		 ORDER BY occurred_at DESC, id DESC LIMIT 1",
	)
	.bind(brand.as_str())
	.bind(lead.as_str())
	.fetch_optional(&mut *conn)
	.await
	.wrap_err("reading who closed a booking")
}

/// The held slots whose hold lapsed by `now`: `(brand, lead, hold_until)`.
pub async fn lapsed_holds(conn: &mut SqliteConnection, now: Timestamp, limit: i64) -> eyre::Result<Vec<(String, String, Timestamp)>> {
	let rows: Vec<(String, String, i64)> =
		sqlx::query_as("SELECT brand_id, lead_id, booking_hold_until FROM leads WHERE booking_status = 'held' AND booking_hold_until <= $1 ORDER BY booking_hold_until LIMIT $2")
			.bind(to_db(now))
			.bind(limit)
			.fetch_all(&mut *conn)
			.await
			.wrap_err("finding the lapsed holds")?;
	rows.into_iter().map(|(b, l, at)| Ok((b, l, from_db(at)?))).collect()
}

async fn with_places(conn: &mut SqliteConnection, rows: Vec<CalendarRow>) -> eyre::Result<Vec<StoredCalendar>> {
	let mut out = Vec::with_capacity(rows.len());
	for (id, brand, name, time_zone, Json(settings), updated_at, updated_by, deleted_at) in rows {
		let places: Vec<String> = sqlx::query_scalar("SELECT location_id FROM calendar_places WHERE calendar_id = $1 ORDER BY location_id")
			.bind(id)
			.fetch_all(&mut *conn)
			.await
			.wrap_err("reading a calendar's places")?;
		out.push(StoredCalendar {
			id,
			brand: BrandId::parse(&brand).wrap_err("a stored calendar's brand")?,
			name,
			time_zone,
			settings,
			places: places.iter().map(|p| LocationId::parse(p)).collect::<Result<_, _>>().wrap_err("a stored calendar's place")?,
			updated_at: from_db(updated_at)?,
			updated_by,
			deleted: deleted_at.is_some(),
		});
	}
	Ok(out)
}

fn member((worker, Json(hours), Json(time_off), active, Json(coverage), priority_bp, commission_bp, updated_at): MemberRow) -> eyre::Result<StoredMember> {
	Ok(StoredMember {
		worker,
		hours: check_hours(&hours).map_err(|p| eyre::eyre!("stored hours of worker {worker} refused: {p:?}"))?,
		time_off,
		active,
		coverage,
		priority_bp,
		commission_bp,
		updated_at: from_db(updated_at)?,
	})
}

fn worker((id, name, email, phone, bound, updated_at): WorkerRow) -> eyre::Result<StoredWorker> {
	Ok(StoredWorker {
		id,
		name,
		email,
		phone,
		bound,
		updated_at: from_db(updated_at)?,
	})
}
