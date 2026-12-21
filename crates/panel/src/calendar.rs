//! The calendars (`panel_core::calendar`): an operator's calendars and workers, changed under
//! optimistic concurrency and kept in an append-only history; the free starts a landing offers;
//! who a `native` slot is given to as its request is journaled, and an operator giving or moving
//! one; a worker's own appointments; the holds that lapse unpaid.
//!
//! ```text
//! landing ─ GET …/slots ─────────────▶ Grid::free (members, their appointments)
//! operator ─ GET …/{id}/slots ────────▶ the same, with who is free at each start
//! landing ─ booking.requested{native} ─▶ journal_in: Grid::check_start, Grid::pick ─▶ booking.assigned (kind booking)
//!                                                     nobody free ─▶ rejected slot_taken, nothing journaled
//! operator ─ assign {worker, start?} ──▶ booking.assigned (kind panel), the worker free and in the calendar
//! due pass ─ held past hold_until ────▶ booking.status_changed{canceled} (kind booking)
//! ```

use std::collections::BTreeSet;

use eyre::WrapErr;
use jiff::{SignedDuration, Timestamp, civil::Date, tz::TimeZone};
use panel_contracts::SCHEMA;
use panel_core::{
	booking::{BookingStatus, Closed, OperatorAction, Provider, Rejection},
	calendar::{FreeDay, Grid, LIMITS, Member, Settings, SlotDay, Slots, TimeOff, check_name, check_time_off},
	event::Envelope,
	ids::{EventId, LeadId, LocationId},
	place::{Editor, FieldErrors, OpeningHours, PlaceSettings, check_hours},
	routing::{Coverage, PostalCode, Why, check_priority},
};
use sa_wire::ids::BrandId;
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use uuid::Uuid;

use crate::{
	Outcome, Panel,
	operator::{ActionError, Actor, Conflict, Done, Pii, idempotent_id, subject_of},
	place::{by, micros, new_change_id},
	store::{
		calendars::{self, StoredCalendar, StoredChange, StoredMember, StoredWorker},
		places,
		reads::{self, AreaRow, LeadRow},
	},
};

/// A calendar as the screens show it, with its workers.
#[derive(Clone, Debug)]
pub struct CalendarView {
	pub calendar: StoredCalendar,
	pub members: Vec<MemberView>,
}

/// A worker's standing in a calendar, with their name.
#[derive(Clone, Debug)]
pub struct MemberView {
	pub member: StoredMember,
	pub name: String,
}

/// A calendar as an operator sends it whole.
#[derive(Clone, Debug)]
pub struct NewCalendar {
	pub name: String,
	pub time_zone: String,
	pub settings: Settings,
	pub places: Vec<LocationId>,
}
impl NewCalendar {
	/// Its fields checked, its name trimmed; the zone it names, resolved.
	fn checked(mut self) -> Result<(Self, TimeZone), CalendarError> {
		let mut bad = self.settings.check();
		match check_name(&self.name) {
			Ok(name) => self.name = name,
			Err(why) => {
				bad.insert("name".into(), why);
			}
		}
		let tz = zone(&self.time_zone);
		if tz.is_none() {
			bad.insert("time_zone".into(), "is not an IANA time zone like Europe/Paris".into());
		}
		let mut seen = BTreeSet::new();
		for (i, p) in self.places.iter().enumerate() {
			if !seen.insert(p.clone()) {
				bad.insert(format!("places[{i}]"), "is named twice".into());
			}
		}
		match tz {
			Some(tz) if bad.is_empty() => Ok((self, tz)),
			_ => Err(CalendarError::Invalid(bad)),
		}
	}
}

#[derive(Clone, Debug, PartialEq)]
pub struct NewWorker {
	pub name: String,
	pub email: String,
	pub phone: Option<String>,
}
impl NewWorker {
	/// Its name trimmed, its email trimmed and lowercase, its phone E.164.
	fn checked(self) -> Result<Self, CalendarError> {
		let mut bad = FieldErrors::new();
		let name = check_name(&self.name).unwrap_or_else(|why| {
			bad.insert("name".into(), why);
			String::new()
		});
		let email = self.email.trim().to_lowercase();
		let email_ok = (3..=254).contains(&email.len())
			&& !email.chars().any(|c| c.is_whitespace() || c.is_control())
			&& email.split_once('@').is_some_and(|(user, host)| !user.is_empty() && host.contains('.') && !host.contains('@'));
		if !email_ok {
			bad.insert("email".into(), "must be an email address".into());
		}
		let phone = self.phone.map(|p| p.trim().to_owned());
		if let Some(p) = &phone
			&& !p
				.strip_prefix('+')
				.is_some_and(|d| (7..=15).contains(&d.len()) && d.bytes().all(|b| b.is_ascii_digit()) && !d.starts_with('0'))
		{
			bad.insert("phone".into(), "must be E.164, e.g. +33612345678".into());
		}
		if bad.is_empty() { Ok(Self { name, email, phone }) } else { Err(CalendarError::Invalid(bad)) }
	}
}

/// A worker's standing in a calendar as an operator sends it whole; `hours` as sent, checked
/// by the places' rule.
#[derive(Clone, Debug)]
pub struct NewMember {
	pub hours: Value,
	pub time_off: Vec<TimeOff>,
	pub active: bool,
	pub coverage: Coverage,
	pub priority_bp: u32,
}
impl NewMember {
	fn checked(self, worker: i64) -> Result<(Vec<OpeningHours>, Self), CalendarError> {
		let mut bad = check_time_off(&self.time_off);
		bad.extend(self.coverage.check());
		if let Err(why) = check_priority(self.priority_bp) {
			bad.insert("priority_bp".into(), why.0);
		}
		let hours = check_hours(&self.hours).unwrap_or_else(|problems| {
			for p in problems {
				bad.insert(p.path.clone(), p.why());
			}
			Vec::new()
		});
		if bad.is_empty() {
			Ok((hours, self))
		} else {
			tracing::debug!(worker, "a worker's week refused");
			Err(CalendarError::Invalid(bad))
		}
	}
}

/// A lead with a slot, as a calendar or a worker reads it.
#[derive(Clone, Debug)]
pub struct Appointment {
	pub lead: LeadRow,
	/// Its creation's PII, for whoever may see it.
	pub pii: Option<Value>,
	/// Who gave its worker the slot last.
	pub assigned: Option<Assigned>,
	/// The panel's latest pick for it, and why.
	pub pick: Option<Picked>,
}

/// The panel's pick of a lead's worker, as journaled, with the settings it ran under.
#[derive(Clone, Debug)]
pub struct Picked {
	pub at: Timestamp,
	pub worker: i64,
	pub why: Why,
	/// The calendar's settings' revision then (1: as created), and their window.
	pub revision: u32,
	pub window_days: u32,
}

/// Who gave a worker a slot, and when: the panel picking as the request was journaled, or an
/// operator.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Assigned {
	/// The operator; `None`: the panel's own pick.
	pub by: Option<Uuid>,
	/// What the panel calls them (`store::users::name_of`); `None` for the panel, or an operator not seen since it keeps names.
	pub by_name: Option<String>,
	pub at: Timestamp,
}

/// Who of a calendar could take a lead's slot at a start: the active workers with no other
/// appointment over it, but the one who has it.
#[derive(Clone, Debug)]
pub struct FreeAt {
	pub start: Timestamp,
	pub end: Timestamp,
	pub workers: Vec<FreeWorker>,
}

#[derive(Clone, Debug)]
pub struct FreeWorker {
	pub worker: i64,
	pub name: String,
	/// Within their hours, off no time off, clear of every buffer: what the landing would offer.
	pub fits: bool,
	/// Whether they cover the lead's area.
	pub covers: bool,
}

/// What a landing is answered for a place's free starts.
#[derive(Clone, Debug, PartialEq)]
pub enum LiveSlots {
	/// The place is in no calendar, or the panel does not know it.
	None,
	/// An admin took the place off the sites.
	Withdrawn,
	Slots(Slots),
}

/// Why a change to a calendar or a worker was not made.
#[derive(Debug, thiserror::Error)]
pub enum CalendarError {
	#[error("not found")]
	NotFound,
	/// What it stands at changed since it was read.
	#[error("changed since it was read")]
	Conflict,
	#[error("invalid: {0:?}")]
	Invalid(FieldErrors),
	#[error("place {0} is in another calendar")]
	PlaceTaken(LocationId),
	/// The place's booking defaults to `native`: it cannot leave its calendar.
	#[error("place {0} books natively: it needs its calendar")]
	NativeWithoutCalendar(LocationId),
	#[error("another worker has that email")]
	EmailTaken,
	/// Picks still in the routing window count commissions in the routing currency.
	#[error("the routing currency cannot change while picks are in the routing window")]
	RoutingCurrencyInUse,
	#[error(transparent)]
	Internal(#[from] eyre::Report),
}

/// A stored or sent time zone, resolved.
fn zone(name: &str) -> Option<TimeZone> {
	TimeZone::get(name).ok()
}

/// Whether a place's settings book natively.
pub(crate) fn books_natively(settings: &PlaceSettings) -> bool {
	settings.get("booking").and_then(|b| b.get("default")).and_then(Value::as_str) == Some(Provider::Native.as_str())
}

pub(crate) fn grid(c: &StoredCalendar) -> eyre::Result<Grid> {
	Ok(Grid {
		tz: TimeZone::get(&c.time_zone).wrap_err_with(|| format!("calendar {}'s time zone {}", c.id, c.time_zone))?,
		settings: c.settings.clone(),
	})
}

fn calendar_json(name: &str, time_zone: &str, settings: &Settings, places: &[LocationId]) -> Value {
	json!({"name": name, "time_zone": time_zone, "settings": settings, "places": places.iter().map(LocationId::as_str).collect::<Vec<_>>()})
}

fn member_json(m: &StoredMember) -> Value {
	json!({"hours": m.hours, "time_off": m.time_off, "active": m.active, "coverage": m.coverage, "priority_bp": m.priority_bp, "commission_bp": m.commission_bp})
}

/// The next token after `last`: `now`, or a microsecond past `last` when that is not before it.
fn next_token(last: Option<Timestamp>, now: Timestamp) -> eyre::Result<Timestamp> {
	match last {
		Some(last) if last >= now => last.checked_add(SignedDuration::from_micros(1)).wrap_err("the next updated_at"),
		_ => Ok(now),
	}
}

impl Panel {
	/// The calendars; with `gmbs`, those holding a place linked to one of them.
	pub async fn calendars(&self, gmbs: Option<&[i64]>) -> eyre::Result<Vec<CalendarView>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection")?;
		let mut out = Vec::new();
		for c in calendars::calendars(&mut conn, gmbs).await? {
			out.push(view(&mut conn, c).await?);
		}
		Ok(out)
	}

	/// A calendar not deleted.
	pub async fn calendar(&self, id: i64) -> eyre::Result<Option<CalendarView>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection")?;
		match calendars::calendar(&mut conn, id).await? {
			Some(c) if !c.deleted => Ok(Some(view(&mut conn, c).await?)),
			_ => Ok(None),
		}
	}

	/// A calendar's changes, newest first; a deleted calendar's too.
	pub async fn calendar_history(&self, id: i64) -> Result<Vec<StoredChange>, CalendarError> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection")?;
		if calendars::calendar(&mut conn, id).await?.is_none() {
			return Err(CalendarError::NotFound);
		}
		Ok(calendars::changes(&mut conn, id).await?)
	}

	/// A brand's new calendar, its places taken from no other.
	pub async fn create_calendar(&self, editor: &Editor, brand: &BrandId, new: NewCalendar, now: Timestamp) -> Result<CalendarView, CalendarError> {
		let (new, _) = new.checked()?;
		let now = micros(now)?;
		let mut tx = self.store.begin_write().await?;
		if let Some(slug) = calendars::taken_place(&mut tx, None, brand, &new.places).await? {
			return Err(CalendarError::PlaceTaken(slug));
		}
		for slug in &new.places {
			places::register(&mut tx, brand, slug, now, by(editor)).await?;
		}
		let id = calendars::insert(&mut tx, brand, &new.name, &new.time_zone, &new.settings, now, by(editor)).await?;
		calendars::set_places(&mut tx, id, brand, &new.places).await?;
		let after = calendar_json(&new.name, &new.time_zone, &new.settings, &new.places);
		calendars::insert_change(&mut tx, new_change_id(now), id, now, "create", None, by(editor), &json!({}), &after).await?;
		let c = calendars::calendar(&mut tx, id).await?.ok_or_else(|| eyre::eyre!("calendar {id} just added"))?;
		let v = view(&mut tx, c).await?;
		tx.commit().await.wrap_err("committing a calendar")?;
		tracing::info!(by = editor.label.as_str(), %brand, id, "calendar added");
		Ok(v)
	}

	/// Replaces a calendar whole: name, zone, settings, places. A place that books natively
	/// does not leave it.
	pub async fn set_calendar(&self, editor: &Editor, id: i64, new: NewCalendar, expected: Timestamp, now: Timestamp) -> Result<CalendarView, CalendarError> {
		let (new, _) = new.checked()?;
		let at = now;
		let now = micros(now)?;
		let mut tx = self.store.begin_write().await?;
		let current = live_calendar(&mut tx, id, expected).await?;
		let routing = &current.settings.routing;
		if new.settings.routing.currency != routing.currency {
			let since = at - SignedDuration::from_hours(24 * i64::from(routing.window_days));
			if !crate::store::routing::picks(&mut tx, id, since).await?.is_empty() {
				return Err(CalendarError::RoutingCurrencyInUse);
			}
		}
		if let Some(slug) = calendars::taken_place(&mut tx, Some(id), &current.brand, &new.places).await? {
			return Err(CalendarError::PlaceTaken(slug));
		}
		let leaving: Vec<LocationId> = current.places.iter().filter(|p| !new.places.contains(p)).cloned().collect();
		native_stays(&mut tx, &current.brand, &leaving).await?;
		let before = calendar_json(&current.name, &current.time_zone, &current.settings, &current.places);
		let mut sorted = new.places.clone();
		sorted.sort();
		let after = calendar_json(&new.name, &new.time_zone, &new.settings, &sorted);
		if before == after {
			let v = view(&mut tx, current).await?;
			return Ok(v);
		}
		let at = next_token(Some(current.updated_at), now)?;
		for slug in &new.places {
			places::register(&mut tx, &current.brand, slug, now, by(editor)).await?;
		}
		calendars::update(&mut tx, id, &new.name, &new.time_zone, &new.settings, at, by(editor)).await?;
		calendars::set_places(&mut tx, id, &current.brand, &new.places).await?;
		calendars::insert_change(&mut tx, new_change_id(now), id, now, "set", None, by(editor), &before, &after).await?;
		let c = calendars::calendar(&mut tx, id).await?.ok_or_else(|| eyre::eyre!("calendar {id} just changed"))?;
		let v = view(&mut tx, c).await?;
		tx.commit().await.wrap_err("committing a calendar")?;
		tracing::info!(by = editor.label.as_str(), id, "calendar changed");
		Ok(v)
	}

	/// Deletes a calendar: gone from every read, its places free, its history kept. Refused
	/// while one of its places books natively.
	pub async fn delete_calendar(&self, editor: &Editor, id: i64, expected: Timestamp, now: Timestamp) -> Result<(), CalendarError> {
		let now = micros(now)?;
		let mut tx = self.store.begin_write().await?;
		let current = live_calendar(&mut tx, id, expected).await?;
		native_stays(&mut tx, &current.brand, &current.places).await?;
		let before = calendar_json(&current.name, &current.time_zone, &current.settings, &current.places);
		calendars::mark_deleted(&mut tx, id, next_token(Some(current.updated_at), now)?, by(editor)).await?;
		calendars::insert_change(&mut tx, new_change_id(now), id, now, "delete", None, by(editor), &before, &json!({})).await?;
		tx.commit().await.wrap_err("committing a calendar's deletion")?;
		tracing::info!(by = editor.label.as_str(), id, "calendar deleted");
		Ok(())
	}

	/// A worker's week, time off and standing in a calendar, replaced whole; `expected`: the
	/// `updated_at` read, `None` for a worker not in it yet.
	pub async fn set_member(&self, editor: &Editor, calendar: i64, worker: i64, new: NewMember, expected: Option<Timestamp>, now: Timestamp) -> Result<CalendarView, CalendarError> {
		let (hours, new) = new.checked(worker)?;
		let now = micros(now)?;
		let mut tx = self.store.begin_write().await?;
		let current = match calendars::calendar(&mut tx, calendar).await? {
			Some(c) if !c.deleted => c,
			_ => return Err(CalendarError::NotFound),
		};
		if calendars::worker_by_id(&mut tx, worker).await?.is_none() {
			return Err(CalendarError::NotFound);
		}
		let members = calendars::members(&mut tx, calendar).await?;
		let was = members.iter().find(|m| m.worker == worker).cloned();
		if expected.map(micros).transpose()? != was.as_ref().map(|m| m.updated_at) {
			return Err(CalendarError::Conflict);
		}
		if was.is_none() && members.len() >= LIMITS.max_members {
			return Err(CalendarError::Invalid(FieldErrors::from([(
				"worker".to_owned(),
				format!("the calendar has {} workers, the most it may", LIMITS.max_members),
			)])));
		}
		let mut member = StoredMember {
			worker,
			hours,
			time_off: new.time_off,
			active: new.active,
			coverage: new.coverage,
			priority_bp: new.priority_bp,
			commission_bp: was.as_ref().and_then(|m| m.commission_bp),
			updated_at: now,
		};
		let before = was.as_ref().map_or_else(|| json!({}), member_json);
		let after = member_json(&member);
		if before != after {
			member.updated_at = next_token(was.as_ref().map(|m| m.updated_at), now)?;
			calendars::set_member(&mut tx, calendar, &member).await?;
			calendars::insert_change(&mut tx, new_change_id(now), calendar, now, "member", Some(worker), by(editor), &before, &after).await?;
		}
		let v = view(&mut tx, current).await?;
		tx.commit().await.wrap_err("committing a calendar's worker")?;
		Ok(v)
	}

	/// Our share of what a worker of a calendar collects, in basis points; `None`: not agreed.
	pub async fn set_commission(&self, editor: &Editor, calendar: i64, worker: i64, commission_bp: Option<u32>, expected: Timestamp, now: Timestamp) -> Result<CalendarView, CalendarError> {
		if commission_bp.is_some_and(|c| c > 10_000) {
			return Err(CalendarError::Invalid(FieldErrors::from([("commission_bp".to_owned(), "must be 0 to 10000 (100 %)".to_owned())])));
		}
		let now = micros(now)?;
		let mut tx = self.store.begin_write().await?;
		let current = match calendars::calendar(&mut tx, calendar).await? {
			Some(c) if !c.deleted => c,
			_ => return Err(CalendarError::NotFound),
		};
		let was = calendars::members(&mut tx, calendar)
			.await?
			.into_iter()
			.find(|m| m.worker == worker)
			.ok_or(CalendarError::NotFound)?;
		if micros(expected)? != was.updated_at {
			return Err(CalendarError::Conflict);
		}
		if was.commission_bp != commission_bp {
			let member = StoredMember {
				commission_bp,
				updated_at: next_token(Some(was.updated_at), now)?,
				..was.clone()
			};
			calendars::set_member(&mut tx, calendar, &member).await?;
			calendars::insert_change(
				&mut tx,
				new_change_id(now),
				calendar,
				now,
				"member",
				Some(worker),
				by(editor),
				&member_json(&was),
				&member_json(&member),
			)
			.await?;
		}
		let v = view(&mut tx, current).await?;
		tx.commit().await.wrap_err("committing a worker's commission")?;
		Ok(v)
	}

	/// Every worker; with `gmbs`, those in a calendar holding a place linked to one of them.
	pub async fn workers(&self, gmbs: Option<&[i64]>) -> eyre::Result<Vec<StoredWorker>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection")?;
		calendars::workers(&mut conn, gmbs).await
	}

	/// The leads of each calendar's places that came in on a UTC day of `[from, to]`, by postal code;
	/// with `gmbs`, the calendars holding a place linked to one of them and those places' leads.
	pub async fn areas(&self, from: Date, to: Date, gmbs: Option<&[i64]>) -> eyre::Result<Vec<(i64, Vec<AreaRow>)>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection")?;
		let mut rows = reads::areas(&mut conn, from, to, gmbs).await?;
		let out = calendars::calendars(&mut conn, gmbs)
			.await?
			.into_iter()
			.map(|c| (c.id, rows.extract_if(.., |r| r.calendar == c.id).collect()))
			.collect();
		assert!(rows.is_empty(), "a counted lead's place is linked, so its calendar is listed: {rows:?}");
		Ok(out)
	}

	pub async fn worker(&self, id: i64) -> eyre::Result<Option<StoredWorker>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection")?;
		calendars::worker_by_id(&mut conn, id).await
	}

	/// A new worker; the first user who signs in with that verified email is them.
	pub async fn add_worker(&self, new: NewWorker, now: Timestamp) -> Result<StoredWorker, CalendarError> {
		let new = new.checked()?;
		let now = micros(now)?;
		let mut tx = self.store.begin_write().await?;
		if calendars::email_taken(&mut tx, &new.email, None).await? {
			return Err(CalendarError::EmailTaken);
		}
		let id = calendars::insert_worker(&mut tx, &new.name, &new.email, new.phone.as_deref(), now).await?;
		let w = calendars::worker_by_id(&mut tx, id).await?.ok_or_else(|| eyre::eyre!("worker {id} just added"))?;
		tx.commit().await.wrap_err("committing a worker")?;
		Ok(w)
	}

	/// A worker's name and contact, replaced whole.
	pub async fn set_worker(&self, id: i64, new: NewWorker, expected: Timestamp, now: Timestamp) -> Result<StoredWorker, CalendarError> {
		let new = new.checked()?;
		let now = micros(now)?;
		let mut tx = self.store.begin_write().await?;
		let current = calendars::worker_by_id(&mut tx, id).await?.ok_or(CalendarError::NotFound)?;
		if micros(expected)? != current.updated_at {
			return Err(CalendarError::Conflict);
		}
		if calendars::email_taken(&mut tx, &new.email, Some(id)).await? {
			return Err(CalendarError::EmailTaken);
		}
		if (new.name.as_str(), new.email.as_str(), new.phone.as_deref()) == (current.name.as_str(), current.email.as_str(), current.phone.as_deref()) {
			return Ok(current);
		}
		calendars::update_worker(&mut tx, id, &new.name, &new.email, new.phone.as_deref(), next_token(Some(current.updated_at), now)?).await?;
		let w = calendars::worker_by_id(&mut tx, id).await?.ok_or_else(|| eyre::eyre!("worker {id} just changed"))?;
		tx.commit().await.wrap_err("committing a worker")?;
		Ok(w)
	}

	/// A place's free starts over `days` local days from `from` for a lead in `area`: those some active
	/// worker covering it is free at. With an area asked, whether anyone covers it.
	pub async fn slots(&self, brand: &BrandId, slug: &LocationId, from: Date, days: u32, area: Option<&PostalCode>, now: Timestamp) -> eyre::Result<LiveSlots> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection")?;
		if places::place(&mut conn, brand, slug).await?.withdrawn {
			return Ok(LiveSlots::Withdrawn);
		}
		let Some(c) = calendars::of_place(&mut conn, brand, slug.as_str()).await? else {
			return Ok(LiveSlots::None);
		};
		let members = covering(&mut conn, c.id, area).await?;
		let covered = area.map(|_| !members.is_empty());
		let days = free(&mut conn, &c, &members, from, days, now)
			.await?
			.into_iter()
			.map(|d| SlotDay {
				date: d.date.to_string(),
				starts: d.starts.into_iter().map(|s| s.time).collect(),
			})
			.collect();
		Ok(LiveSlots::Slots(Slots {
			time_zone: c.time_zone,
			duration_minutes: c.settings.duration_minutes,
			prepay: c.settings.prepay,
			days,
			covered,
		}))
	}

	/// A calendar's free starts over `days` local days from `from` for a lead in `area`, each with who
	/// is free at it, as its landings offer them; and its time zone.
	pub async fn free_starts(&self, calendar: i64, from: Date, days: u32, area: Option<&PostalCode>, now: Timestamp) -> Result<(String, Vec<FreeDay>), CalendarError> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection")?;
		let c = match calendars::calendar(&mut conn, calendar).await? {
			Some(c) if !c.deleted => c,
			_ => return Err(CalendarError::NotFound),
		};
		let members = covering(&mut conn, c.id, area).await?;
		let days = free(&mut conn, &c, &members, from, days, now).await?;
		Ok((c.time_zone, days))
	}

	/// The leads of a calendar's places with a slot starting in `[from, to)`.
	pub async fn appointments(&self, calendar: i64, from: Timestamp, to: Timestamp, gmbs: Option<&[i64]>, pii: Pii) -> Result<Vec<Appointment>, CalendarError> {
		let rows = {
			let mut conn = self.store.pool().acquire().await.wrap_err("a connection")?;
			match calendars::calendar(&mut conn, calendar).await? {
				Some(c) if !c.deleted => {}
				_ => return Err(CalendarError::NotFound),
			}
			reads::slotted(&mut conn, calendar, from, to, gmbs).await?
		};
		Ok(self.appointed(rows, pii).await?)
	}

	/// Who of the calendar is free to take a lead's slot at `start` (its own start when `None`).
	pub async fn free_workers(&self, calendar: i64, brand: &BrandId, lead: &LeadId, start: Option<Timestamp>, now: Timestamp) -> Result<FreeAt, CalendarError> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection")?;
		let c = match calendars::calendar(&mut conn, calendar).await? {
			Some(c) if !c.deleted => c,
			_ => return Err(CalendarError::NotFound),
		};
		let row = reads::lead(&mut conn, brand, lead).await?.ok_or(CalendarError::NotFound)?;
		if row.location_id.as_ref().is_none_or(|l| !c.places.iter().any(|p| p.as_str() == l)) {
			return Err(CalendarError::NotFound);
		}
		let start = start
			.or(row.booking.start_at)
			.ok_or_else(|| CalendarError::Invalid(FieldErrors::from([("start_at".to_owned(), "is required: the lead has no slot yet".to_owned())])))?;
		let g = grid(&c)?;
		let end = match (row.booking.start_at, row.booking.end_at) {
			(Some(s), Some(e)) if s == start => e,
			_ => g.end(start),
		};
		let stored: Vec<StoredMember> = calendars::members(&mut conn, c.id)
			.await?
			.into_iter()
			.filter(|m| m.active && Some(m.worker) != row.booking.worker)
			.collect();
		let ids: Vec<i64> = stored.iter().map(|m| m.worker).collect();
		let day = SignedDuration::from_hours(24);
		let busy = calendars::busy(&mut conn, &ids, start - day, start + day, now, Some((brand.as_str(), lead.as_str()))).await?;
		let mut workers = Vec::new();
		for s in &stored {
			let m = &as_member(s);
			if busy.iter().any(|b| b.worker == m.worker && b.start < end && start < b.end) {
				continue;
			}
			let name = calendars::worker_by_id(&mut conn, m.worker)
				.await?
				.ok_or_else(|| eyre::eyre!("calendar {calendar} names worker {}, who is not there", m.worker))?
				.name;
			workers.push(FreeWorker {
				worker: m.worker,
				name,
				fits: g.is_free(m, &busy, start),
				covers: s.coverage.covers(row.postal_code.as_ref()),
			});
		}
		Ok(FreeAt { start, end, workers })
	}

	/// Binds the worker with this email to the user `sub`, the first time a user with it
	/// verified comes: nothing when the email is not verified, no worker has it, or one is bound.
	pub async fn bind_worker(&self, sub: Uuid, email: &str, verified: bool) -> eyre::Result<()> {
		if !verified {
			return Ok(());
		}
		let email = email.trim().to_lowercase();
		{
			let mut conn = self.store.pool().acquire().await.wrap_err("a connection")?;
			if calendars::unbound(&mut conn, sub, &email).await?.is_none() {
				return Ok(());
			}
		}
		let mut tx = self.store.begin_write().await?;
		if let Some(worker) = calendars::unbound(&mut tx, sub, &email).await? {
			calendars::bind(&mut tx, worker, sub).await?;
			tx.commit().await.wrap_err("committing a worker's binding")?;
			tracing::info!(worker, "a worker signed in for the first time");
		}
		Ok(())
	}

	/// The jobs feed after `after`, at most `limit`.
	pub async fn job_feed(&self, after: i64, limit: i64) -> eyre::Result<Vec<sa_wire::feeds::Job>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for the jobs feed")?;
		crate::store::bookings::job_feed(&mut conn, after, limit).await
	}

	/// An operator gives a lead's slot to a worker of its place's calendar, or moves it
	/// (`booking.assigned`): the worker active there and free at the start, by their week, time
	/// off and other appointments. A held slot stays held as long as it was.
	#[expect(clippy::too_many_arguments, reason = "the lead, the worker, the start and the key, each named at the call site")]
	pub async fn assign_once(
		&self,
		by: Actor,
		brand: &BrandId,
		lead: &LeadId,
		worker: i64,
		start: Option<Timestamp>,
		now: Timestamp,
		key: Option<&str>,
	) -> Result<Done<EventId>, ActionError> {
		let id = key.map(|k| idempotent_id(by, &format!("booking_assign/{brand}/{lead}"), k));
		if let Some(done) = self.replayed(by, id).await? {
			return Ok(done.map(|(_, e)| e));
		}
		let mut tx = self.store.begin_write().await?;
		let current = reads::lead(&mut tx, brand, lead).await?.ok_or(ActionError::NotFound)?;
		let b = &current.booking;
		if !b.status.allows(OperatorAction::Assign) {
			return Err(ActionError::Conflict(if b.status == BookingStatus::Done { Conflict::BookingDone } else { Conflict::NotBooked }));
		}
		if start.is_some() && b.provider.is_some_and(Provider::has_adapter) {
			return Err(ActionError::Invalid(panel_core::Invalid::new("start_at: a provider's slot moves at the provider")));
		}
		let start = start
			.or(b.start_at)
			.ok_or_else(|| ActionError::Invalid(panel_core::Invalid::new("start_at is required: the lead has no slot yet")))?;
		let calendar = match &current.location_id {
			Some(slug) => calendars::of_place(&mut tx, brand, slug).await?,
			None => None,
		}
		.ok_or(ActionError::Conflict(Conflict::NoCalendar))?;
		let g = grid(&calendar)?;
		if !active(&mut tx, calendar.id).await?.iter().any(|m| m.worker == worker) {
			return Err(ActionError::Conflict(Conflict::WorkerUnavailable));
		}
		let end = match (b.start_at, b.end_at) {
			(Some(s), Some(e)) if s == start => e,
			_ => g.end(start),
		};
		// The operator's call: past the worker's hours and buffers, only not over another of theirs.
		let day = SignedDuration::from_hours(24);
		let busy = calendars::busy(&mut tx, &[worker], start - day, start + day, now, Some((brand.as_str(), lead.as_str()))).await?;
		if busy.iter().any(|b| b.start < end && start < b.end) {
			return Err(ActionError::Conflict(Conflict::WorkerBusy));
		}
		let mut properties = json!({"workerId": worker, "startAt": start.to_string(), "endAt": end.to_string()});
		if let Some(hold) = b.hold_until {
			properties["holdUntil"] = json!(hold.to_string());
		}
		// After every event of the lead, whatever a source's clock said: the fold reads it last.
		let at = now.max(current.last_event_at + SignedDuration::from_micros(1));
		let raw = json!({
			"id": id.unwrap_or_else(|| new_change_id(now)).to_string(),
			"schema": SCHEMA,
			"type": "booking.assigned",
			"typeVersion": 1,
			"occurredAt": at.to_string(),
			"source": {"kind": "panel", "id": by.0.to_string()},
			"subject": subject_of(&current),
			"properties": properties,
		});
		let (outcome, env) = self.write_own_in(&mut tx, raw, now).await?.map_err(ActionError::Invalid)?;
		match outcome {
			Outcome::Accepted { .. } => {
				tx.commit().await.wrap_err("committing an assignment")?;
				tracing::info!(user_id = %by.0, %brand, worker, "a slot given to a worker");
				Ok(Done { value: env.id, replayed: false })
			}
			// The same key twice at once: the other request journaled it first.
			other => {
				drop(tx);
				match self.replayed(by, id).await? {
					Some(done) => Ok(done.map(|(_, e)| e)),
					None => Err(ActionError::Internal(eyre::eyre!("an assignment was not journaled: {other:?}"))),
				}
			}
		}
	}

	/// Cancels the held slots whose hold lapsed unpaid (`booking.status_changed`, kind
	/// booking): how many.
	pub async fn release_lapsed_holds(&self, now: Timestamp) -> eyre::Result<u64> {
		let due = {
			let mut conn = self.store.pool().acquire().await.wrap_err("a connection")?;
			calendars::lapsed_holds(&mut conn, now, 100).await?
		};
		let mut released = 0;
		for (brand, lead, until) in due {
			let mut tx = self.store.begin_write().await?;
			// Looked at again under the lock: a deposit paid since keeps its slot.
			let (b, l) = (BrandId::parse(&brand)?, LeadId::parse(&lead)?);
			let still = reads::lead(&mut tx, &b, &l)
				.await?
				.is_some_and(|r| r.booking.status == BookingStatus::Held && r.booking.hold_until == Some(until));
			if !still {
				continue;
			}
			match self.write_own_in(&mut tx, lapse(&brand, &lead, until), now).await? {
				Ok((Outcome::Accepted { .. }, _)) => {
					tx.commit().await.wrap_err("committing a lapsed hold")?;
					released += 1;
				}
				Ok((Outcome::Duplicate, _)) => {}
				Ok((other, _)) => eyre::bail!("a lapsed hold of {brand}/{lead} was not released: {other:?}"),
				Err(e) => eyre::bail!("a lapsed hold of {brand}/{lead} refused: {e}"),
			}
		}
		if released > 0 {
			tracing::info!(released, "lapsed holds released");
		}
		Ok(released)
	}

	/// Who a `native` request is given to, under the journal's write lock, its own event already
	/// projected: the `booking.assigned` to journal beside it, or why it is refused.
	pub(crate) async fn native_assignment(&self, tx: &mut SqliteConnection, env: &Envelope, start: Timestamp, now: Timestamp) -> eyre::Result<Result<Value, Outcome>> {
		let brand = &env.subject.brand_id;
		let lead = env.subject.lead_id.as_ref().ok_or_else(|| eyre::eyre!("a registered booking.requested names its lead"))?;
		let Some(current) = reads::lead(tx, brand, lead).await? else {
			return Ok(Err(Outcome::Deferred(panel_core::Invalid::new(
				"subject.lead_id names no lead yet: send again after its lead.created",
			))));
		};
		if current.booking.status != BookingStatus::Requested {
			return Ok(Err(Outcome::Rejected(Rejection::AlreadyBooked.reason())));
		}
		let calendar = match &current.location_id {
			Some(slug) => calendars::of_place(tx, brand, slug).await?,
			None => None,
		};
		let Some(calendar) = calendar else {
			return Ok(Err(Outcome::Rejected(Rejection::NativeWithoutCalendar.reason())));
		};
		let g = grid(&calendar)?;
		if let Err(r) = g.check_start(start, now) {
			return Ok(Err(Outcome::Rejected(r.reason())));
		}
		let area = current.postal_code.clone();
		let eligible = crate::routing::eligible(tx, &calendar, area.as_ref(), start, now).await?;
		let Some(ranking) = eligible.ranking else {
			let refused = eligible.refusal().expect("nobody eligible is a refusal");
			return Ok(Err(Outcome::Rejected(refused.reason())));
		};
		let draw = self.key.routing_draw(env.id.raw());
		let (worker, mode) = ranking.pick(draw);
		let why = Why {
			calendar_id: calendar.id,
			area,
			mode,
			draw: i64::try_from(draw).expect("a draw is below 2^53"),
			explore_bp: ranking.explore_bp,
			prior_assignments: calendar.settings.routing.prior_assignments,
			currency: calendar.settings.routing.currency.clone(),
			calendar_assignments: eligible.total.assignments,
			calendar_value: eligible.total.value,
			candidates: ranking.scored,
			excluded: eligible.excluded,
		};
		let mut properties = json!({"workerId": worker, "startAt": start.to_string(), "endAt": g.end(start).to_string(), "routing": why});
		if calendar.settings.prepay.is_some() {
			properties["holdUntil"] = json!((now + SignedDuration::from_mins(LIMITS.hold_minutes)).min(start - SignedDuration::from_micros(1)).to_string());
		}
		// After the request whatever its clock said, so the fold reads it second.
		let at = now.max(env.occurred_at + SignedDuration::from_micros(1));
		Ok(Ok(json!({
			"id": crate::derived_id(b"sa-panel/booking-assigned/v1/", &[env.id.raw().as_bytes()]).to_string(),
			"schema": SCHEMA,
			"type": "booking.assigned",
			"typeVersion": 1,
			"occurredAt": at.to_string(),
			"source": {"kind": "booking", "id": Provider::Native.as_str()},
			"subject": subject_of(&current),
			"properties": properties,
		})))
	}

	pub(crate) async fn appointed(&self, rows: Vec<LeadRow>, pii: Pii) -> eyre::Result<Vec<Appointment>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection")?;
		let mut out = Vec::with_capacity(rows.len());
		for lead in rows {
			let pii = match (pii, &lead.creation) {
				(Pii::Reveal, Some(sealed)) => self.open_pii(sealed)?,
				_ => None,
			};
			let assigned = calendars::last_assigned(&mut conn, &lead.brand_id, &lead.lead_id).await?;
			let pick = match crate::store::routing::pick_of(&mut conn, &lead.brand_id, &lead.lead_id).await? {
				Some((at, worker, why)) => {
					let (revision, settings) = calendars::settings_at(&mut conn, why.calendar_id, at).await?;
					Some(Picked {
						at,
						worker,
						why,
						revision,
						window_days: settings.routing.window_days,
					})
				}
				None => None,
			};
			out.push(Appointment { lead, pii, assigned, pick });
		}
		Ok(out)
	}
}

/// The cancellation of a hold that lapsed at `until`: one event however often it is written.
pub(crate) fn lapse(brand: &str, lead: &str, until: Timestamp) -> Value {
	let id = crate::derived_id(b"sa-panel/hold-lapsed/v1/", &[brand.as_bytes(), lead.as_bytes(), &until.as_microsecond().to_be_bytes()]);
	json!({
		"id": id.to_string(),
		"schema": SCHEMA,
		"type": "booking.status_changed",
		"typeVersion": 1,
		"occurredAt": until.to_string(),
		"source": {"kind": "booking", "id": Provider::Native.as_str()},
		"subject": {"brandId": brand, "leadId": lead},
		"properties": {"status": Closed::Canceled.as_str()},
	})
}

/// A calendar not deleted, standing at `expected`.
async fn live_calendar(conn: &mut SqliteConnection, id: i64, expected: Timestamp) -> Result<StoredCalendar, CalendarError> {
	let current = match calendars::calendar(conn, id).await? {
		Some(c) if !c.deleted => c,
		_ => return Err(CalendarError::NotFound),
	};
	if micros(expected)? != current.updated_at {
		return Err(CalendarError::Conflict);
	}
	Ok(current)
}

/// Refuses when one of `leaving` books natively: it would book in no calendar.
async fn native_stays(conn: &mut SqliteConnection, brand: &BrandId, leaving: &[LocationId]) -> Result<(), CalendarError> {
	for slug in leaving {
		if places::place(conn, brand, slug).await?.settings.is_some_and(|s| books_natively(&s.settings)) {
			return Err(CalendarError::NativeWithoutCalendar(slug.clone()));
		}
	}
	Ok(())
}

/// A calendar's free starts over `days` local days from `from`, among `members`' appointments in any calendar.
async fn free(conn: &mut SqliteConnection, c: &StoredCalendar, members: &[Member], from: Date, days: u32, now: Timestamp) -> eyre::Result<Vec<FreeDay>> {
	let g = grid(c)?;
	let start = from.to_zoned(g.tz.clone()).wrap_err("a day's start")?.timestamp() - SignedDuration::from_hours(24);
	let last = from
		.checked_add(jiff::Span::new().days(i64::from(days)))
		.wrap_err("the last day")?
		.to_zoned(g.tz.clone())
		.wrap_err("a day's start")?
		.timestamp()
		+ SignedDuration::from_hours(24);
	let workers: Vec<i64> = members.iter().map(|m| m.worker).collect();
	let busy = calendars::busy(conn, &workers, start, last, now, None).await?;
	Ok(g.free(members, &busy, now, from, days))
}

/// A calendar's active workers covering `area` (`None`: a lead that said none).
async fn covering(conn: &mut SqliteConnection, calendar: i64, area: Option<&PostalCode>) -> eyre::Result<Vec<Member>> {
	Ok(calendars::members(conn, calendar)
		.await?
		.iter()
		.filter(|m| m.active && m.coverage.covers(area))
		.map(as_member)
		.collect())
}

pub(crate) fn as_member(m: &StoredMember) -> Member {
	Member {
		worker: m.worker,
		hours: m.hours.clone(),
		time_off: m.time_off.clone(),
	}
}

/// A calendar's active workers.
pub(crate) async fn active(conn: &mut SqliteConnection, calendar: i64) -> eyre::Result<Vec<Member>> {
	Ok(calendars::members(conn, calendar).await?.iter().filter(|m| m.active).map(as_member).collect())
}

async fn view(conn: &mut SqliteConnection, calendar: StoredCalendar) -> eyre::Result<CalendarView> {
	let mut members = Vec::new();
	for member in calendars::members(conn, calendar.id).await? {
		let name = calendars::worker_by_id(conn, member.worker)
			.await?
			.ok_or_else(|| eyre::eyre!("calendar {} names worker {}, who is not there", calendar.id, member.worker))?
			.name;
		members.push(MemberView { member, name });
	}
	Ok(CalendarView { calendar, members })
}
