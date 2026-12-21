//! Who of a calendar's workers gets a native request (`panel_core::routing`), from what the
//! projections hold under the caller's transaction, and what an operator reads of it: each worker's
//! standing, and the next pick previewed.
//!
//! ```text
//! members ─ active? covers the lead's area? free at the start (Grid)? ─▶ candidates | excluded{why}
//! leads + payments of the calendar's places, slot started in [now − window, now − maturity) ─▶ records
//! rank(candidates, the calendar's record) ─▶ Ranking ─ pick(draw) ─▶ the worker, journaled with its Why
//! ```

use std::collections::BTreeMap;

use eyre::WrapErr;
use jiff::{SignedDuration, Timestamp, ToSpan, civil::Date, tz::TimeZone};
use panel_core::{
	booking::{BookingStatus, Rejection},
	place::FieldErrors,
	routing::{Candidate, Changed, Excluded, Mode, Out, PostalCode, Ranking, Record, Routing, Scored, Setting, WHOLE_PPM, check_priority, rank},
};
use sqlx::SqliteConnection;

use crate::{
	Panel,
	calendar::{CalendarError, as_member, grid},
	store::{
		calendars::{self, StoredCalendar, StoredChange, StoredMember, StoredWorker},
		routing::{self as picks, Counted, Made, Outcome},
	},
};

/// Who of a calendar could take a request at a start, ranked, and who could not.
#[derive(Clone, Debug)]
pub struct Eligible {
	/// `None`: nobody could.
	pub ranking: Option<Ranking>,
	pub excluded: Vec<Out>,
	/// The calendar's record the evs were weighed against.
	pub total: Record,
	/// The active workers covering the area, free or not.
	pub covering: usize,
}

impl Eligible {
	/// Why nobody gets it, when nobody does.
	pub fn refusal(&self) -> Option<Rejection> {
		match (&self.ranking, self.covering) {
			(Some(_), _) => None,
			(None, 0) => Some(Rejection::AreaNotCovered),
			(None, _) => Some(Rejection::SlotTaken),
		}
	}
}

/// A worker's standing in a calendar.
#[derive(Clone, Debug)]
pub struct WorkerStanding {
	pub member: StoredMember,
	pub name: String,
	/// Their record, ev and score as a pick would rank them now (`p_ppm` and `day_load` aside).
	pub scored: Scored,
	/// Their rank among the calendar's active workers, 1 the first; `None`: inactive.
	pub rank: Option<usize>,
	/// Their ev split: their own record's mean commission (`None`: none counted), and its weight
	/// in millionths against the calendar's mean, which carries the rest.
	pub measured_millicents: Option<i64>,
	pub own_ppm: u32,
	/// Of their counted assignments: closed done, no-show, still booked, with a payment, and done
	/// without one.
	pub done: u32,
	pub no_show: u32,
	pub open: u32,
	pub paid: u32,
	pub done_unpaid: u32,
	/// What their counted assignments' payments billed.
	pub billed: i64,
	pub rates: Rates,
	/// Of them, those the random share gave them.
	pub explored: Record,
	/// Of the panel's picks within the window: theirs against what the picks implied.
	pub shares: Shares,
	/// The same, by local week (its Monday), oldest first, every week of the window.
	pub weeks: Vec<(Date, Shares)>,
	/// Slots operators gave them within the window.
	pub operator_assigns: u32,
}

/// What a worker received of a set of picks against what those picks implied.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Shares {
	/// The picks that chose them, and of those, the ones drawn at random.
	pub received: u32,
	pub explored: u32,
	/// Σp over the picks they were a candidate of, in millionths: how many they were to receive.
	pub implied_ppm: u64,
	/// Σp(1−p), in millionths: the variance of what they receive, the band around implied.
	pub variance_ppm: u64,
}

impl Shares {
	fn add(&mut self, made: &Made, worker: i64) {
		if made.worker == worker {
			self.received += 1;
			self.explored += u32::from(made.why.mode == Mode::Explore);
		}
		if let Some(c) = made.why.candidates.iter().find(|c| c.worker_id == worker) {
			let p = u64::from(c.p_ppm);
			self.implied_ppm += p;
			self.variance_ppm += p * (u64::from(WHOLE_PPM) - p) / u64::from(WHOLE_PPM);
		}
	}
}

/// Rates over counted assignments; `None` where nothing is counted to divide by.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Rates {
	/// Of the assignments, in millionths: the no-shows, and those with a payment.
	pub no_show_ppm: Option<u32>,
	pub paid_ppm: Option<u32>,
	/// What a paid one billed on average, in minor units.
	pub billed_per_paid: Option<i64>,
}

impl Rates {
	fn of<'a>(counted: impl Iterator<Item = &'a Counted>) -> Self {
		let (mut n, mut no_show, mut paid, mut billed) = (0_u64, 0_u64, 0_u64, 0_i64);
		for c in counted {
			n += 1;
			no_show += u64::from(c.status == BookingStatus::NoShow);
			if c.paid {
				paid += 1;
				billed += c.billed;
			}
		}
		let ppm = |k: u64| (n > 0).then(|| u32::try_from(k * u64::from(WHOLE_PPM) / n).expect("at most a whole"));
		Self {
			no_show_ppm: ppm(no_show),
			paid_ppm: ppm(paid),
			billed_per_paid: (paid > 0).then(|| billed / i64::try_from(paid).expect("a window's assignments fit")),
		}
	}
}

/// A change of the calendar within the window that moves the shares: a marker on their series.
#[derive(Clone, Debug)]
pub struct Marker {
	pub at: Timestamp,
	/// What the panel calls whoever made it.
	pub by: String,
	/// `None`: the calendar's settings.
	pub worker: Option<i64>,
	pub changed: Changed,
	/// What it moved, before and after: the routing settings (none before routing was brought
	/// in), `active`, the coverage or the priority; neither for a worker joining.
	pub from: Option<Setting>,
	pub to: Option<Setting>,
}

/// The random share over a local month (its first day).
#[derive(Clone, Debug)]
pub struct ExploredMonth {
	pub month: Date,
	pub picks: u32,
	/// The random picks each worker got, by worker id.
	pub explored: BTreeMap<i64, u32>,
	/// What the random picks gave up against always taking the first: Σ(first's ev − chosen's ev),
	/// in thousandths of a minor unit.
	pub given_up_millicents: i64,
}

/// The calendar's settings as they stand: their revision, who saved it, and when.
#[derive(Clone, Debug)]
pub struct Revision {
	/// 1 the calendar's creation.
	pub n: u32,
	pub by: String,
	pub at: Timestamp,
}

/// A calendar's workers as routing sees them.
#[derive(Clone, Debug)]
pub struct Standing {
	pub calendar: StoredCalendar,
	/// The assignments counted started in `[counted_from, counted_to)`; the picks counted were made
	/// since `counted_from`.
	pub counted_from: Timestamp,
	pub counted_to: Timestamp,
	pub total: Record,
	/// The calendar's mean commission per assignment, in thousandths of a minor unit: the prior
	/// every ev is pulled toward; `None`: none counted.
	pub mean_millicents: Option<i64>,
	/// Over every counted assignment, against each worker's own.
	pub rates: Rates,
	/// Done without a payment, per worker with a counted assignment, in thousandths.
	pub done_unpaid_per_worker_milli: Option<u32>,
	/// The panel's picks within the window.
	pub picks: u32,
	pub revision: Revision,
	/// Oldest first.
	pub markers: Vec<Marker>,
	/// Oldest first, every month of the window.
	pub exploration: Vec<ExploredMonth>,
	/// In the order a pick would rank them with everyone free.
	pub workers: Vec<WorkerStanding>,
}

/// One worker's picks in a calendar, and their ev as each pick weighed it.
#[derive(Clone, Debug)]
pub struct WorkerPicks {
	pub maturity_days: u32,
	/// When they joined the calendar.
	pub joined_at: Timestamp,
	/// Every calendar they are a member of, this one included, as the calendars are listed.
	pub memberships: Vec<Membership>,
	/// Newest first.
	pub picks: Vec<Outcome>,
	/// Oldest first: each pick they were a candidate of.
	pub series: Vec<EvPoint>,
}

/// A worker's place in one of their calendars.
#[derive(Clone, Debug)]
pub struct Membership {
	pub calendar: i64,
	pub name: String,
	/// Among its active workers, 1 the first; `None`: inactive there.
	pub rank: Option<usize>,
	/// Its active workers.
	pub routed: usize,
}

/// A worker's ev and score as a pick weighed them, and their own record's mean then (`None`:
/// none counted).
#[derive(Clone, Copy, Debug)]
pub struct EvPoint {
	pub at: Timestamp,
	pub ev_millicents: i64,
	pub score_millicents: i64,
	pub measured_millicents: Option<i64>,
}

/// What the window's picks would have implied had one worker had another priority.
#[derive(Clone, Debug)]
pub struct WhatIf {
	pub worker: i64,
	pub priority_bp: u32,
	/// By worker id: implied as the picks were, and as they would have been, in millionths.
	pub implied_ppm: BTreeMap<i64, (u64, u64)>,
	/// The preview's own candidates under it.
	pub candidates: Vec<Scored>,
}

/// Who the next request at a start, from an area, would go to.
#[derive(Clone, Debug)]
pub struct Preview {
	pub start: Timestamp,
	pub end: Timestamp,
	pub area: Option<PostalCode>,
	/// Why such a request would be refused.
	pub refused: Option<Rejection>,
	pub eligible: Eligible,
	pub what_if: Option<WhatIf>,
}

fn days(n: u32) -> SignedDuration {
	SignedDuration::from_hours(24 * i64::from(n))
}

/// The window a calendar's records count, as of `now`.
fn counted_window(c: &StoredCalendar, now: Timestamp) -> (Timestamp, Timestamp) {
	let r = &c.settings.routing;
	(now - days(r.window_days), now - days(r.maturity_days))
}

/// The calendar's counted assignments as of `now`, each worker's record, and the calendar's.
async fn records(conn: &mut SqliteConnection, c: &StoredCalendar, now: Timestamp) -> eyre::Result<(Vec<Counted>, BTreeMap<i64, Record>, Record)> {
	let (from, to) = counted_window(c, now);
	let counted = picks::counted(conn, c.id, &c.settings.routing.currency, from, to).await?;
	let mut by_worker: BTreeMap<i64, Record> = BTreeMap::new();
	for n in &counted {
		let r = by_worker.entry(n.worker).or_default();
		*r = *r
			+ Record {
				assignments: 1,
				value: n.commission,
			};
	}
	let total = by_worker.values().fold(Record::default(), |a, r| a + *r);
	Ok((counted, by_worker, total))
}

/// Who of calendar `c` could take a request from `area` at `start`, ranked by the records as of
/// `now`. Under a write transaction when the pick follows.
pub(crate) async fn eligible(conn: &mut SqliteConnection, c: &StoredCalendar, area: Option<&PostalCode>, start: Timestamp, now: Timestamp) -> eyre::Result<Eligible> {
	let g = grid(c)?;
	let members = calendars::members(conn, c.id).await?;
	let covering: Vec<&StoredMember> = members.iter().filter(|m| m.active && m.coverage.covers(area)).collect();
	let ids: Vec<i64> = covering.iter().map(|m| m.worker).collect();
	let day = SignedDuration::from_hours(24);
	let busy = calendars::busy(conn, &ids, start - day, start + day, now, None).await?;
	let local_day = start.to_zoned(g.tz.clone()).date();
	let (_, by_worker, total) = records(conn, c, now).await?;
	let mut candidates = Vec::new();
	let mut excluded = Vec::new();
	for m in &members {
		let why = if !m.active {
			Some(Excluded::Inactive)
		} else if !m.coverage.covers(area) {
			Some(Excluded::NotCovering)
		} else if !g.is_free(&as_member(m), &busy, start) {
			Some(Excluded::NotFree)
		} else {
			None
		};
		match why {
			Some(why) => excluded.push(Out { worker_id: m.worker, why }),
			None => candidates.push(Candidate {
				worker: m.worker,
				priority_bp: m.priority_bp,
				day_load: u32::try_from(busy.iter().filter(|b| b.worker == m.worker && b.start.to_zoned(g.tz.clone()).date() == local_day).count()).expect("a day's appointments fit"),
				// No counted assignment yet: a record of none.
				record: by_worker.get(&m.worker).copied().unwrap_or_default(),
			}),
		}
	}
	Ok(Eligible {
		ranking: (!candidates.is_empty()).then(|| rank(&candidates, total, &c.settings.routing)),
		excluded,
		total,
		covering: covering.len(),
	})
}

fn live(c: Option<StoredCalendar>) -> Result<StoredCalendar, CalendarError> {
	match c {
		Some(c) if !c.deleted => Ok(c),
		_ => Err(CalendarError::NotFound),
	}
}

/// The changes since `from` that move a calendar's shares, oldest first.
fn markers(changes: &[StoredChange], from: Timestamp) -> eyre::Result<Vec<Marker>> {
	let mut out = Vec::new();
	for c in changes.iter().rev().filter(|c| c.at >= from) {
		let value = |side: &serde_json::Value, changed: Changed| -> eyre::Result<Option<Setting>> {
			fn parse<T: serde::de::DeserializeOwned>(v: Option<&serde_json::Value>) -> eyre::Result<Option<T>> {
				Ok(v.cloned().map(serde_json::from_value).transpose()?)
			}
			let got = match changed {
				Changed::Settings => parse(side.get("settings").and_then(|s| s.get("routing"))).map(|r| r.map(|r| Setting::Routing(Box::new(r)))),
				Changed::Active => parse(side.get("active")).map(|v| v.map(Setting::Active)),
				Changed::Coverage => parse(side.get("coverage")).map(|v| v.map(Setting::Coverage)),
				Changed::Priority => parse(side.get("priority_bp")).map(|v| v.map(Setting::Priority)),
				Changed::Joined => Ok(None),
			};
			got.wrap_err_with(|| format!("calendar change {}: its {}", c.id, changed.as_str()))
		};
		let mut mark = |changed| -> eyre::Result<()> {
			out.push(Marker {
				at: c.at,
				by: c.by.clone(),
				worker: c.worker,
				changed,
				from: value(&c.before, changed)?,
				to: value(&c.after, changed)?,
			});
			Ok(())
		};
		let differs = |key: &str| c.before.get(key) != c.after.get(key);
		match c.kind.as_str() {
			"set" if differs("settings") => mark(Changed::Settings)?,
			"member" if c.before.as_object().is_some_and(|o| o.is_empty()) => mark(Changed::Joined)?,
			"member" =>
				for (key, changed) in [("active", Changed::Active), ("coverage", Changed::Coverage), ("priority_bp", Changed::Priority)] {
					if differs(key) {
						mark(changed)?;
					}
				},
			_ => {}
		}
	}
	Ok(out)
}

/// The members of a calendar as a pick would rank them with everyone free, each with their rank
/// among the active ones.
fn ordered(members: &[StoredMember], by_worker: &BTreeMap<i64, Record>, total: Record, routing: &Routing) -> Vec<(Scored, Option<usize>)> {
	if members.is_empty() {
		return Vec::new();
	}
	let candidates: Vec<Candidate> = members
		.iter()
		.map(|m| Candidate {
			worker: m.worker,
			priority_bp: m.priority_bp,
			day_load: 0,
			// No counted assignment yet: a record of none.
			record: by_worker.get(&m.worker).copied().unwrap_or_default(),
		})
		.collect();
	let mut routed = 0;
	rank(&candidates, total, routing)
		.scored
		.into_iter()
		.map(|s| {
			let active = members.iter().find(|m| m.worker == s.worker_id).expect("ranked from the members").active;
			(
				s,
				active.then(|| {
					routed += 1;
					routed
				}),
			)
		})
		.collect()
}

/// The local Mondays (`month`: first days) from `from`'s to `to`'s, both in.
fn periods(tz: &TimeZone, from: Timestamp, to: Timestamp, month: bool) -> Vec<Date> {
	let start = |t: Timestamp| {
		let d = t.to_zoned(tz.clone()).date();
		if month {
			d.first_of_month()
		} else {
			d - i64::from(d.weekday().to_monday_zero_offset()).days()
		}
	};
	let (mut d, last) = (start(from), start(to));
	let mut out = Vec::new();
	while d <= last {
		out.push(d);
		d = if month { d + 1.month() } else { d + 1.week() };
	}
	out
}

fn period_of(periods: &[Date], tz: &TimeZone, at: Timestamp) -> usize {
	let d = at.to_zoned(tz.clone()).date();
	periods.iter().rposition(|p| *p <= d).expect("a pick within the window falls in one of its periods")
}

impl Panel {
	/// Each worker of a calendar as routing sees them now: their record, ev and score, what they
	/// received against what the picks implied, overall and by week; the changes that moved it,
	/// and what the random share cost by month.
	pub async fn standing(&self, calendar: i64, now: Timestamp) -> Result<Standing, CalendarError> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection")?;
		let c = live(calendars::calendar(&mut conn, calendar).await?)?;
		let tz = grid(&c)?.tz;
		let (counted, by_worker, total) = records(&mut conn, &c, now).await?;
		let (counted_from, counted_to) = counted_window(&c, now);
		let made = picks::picks(&mut conn, c.id, counted_from).await?;
		let assigns = picks::operator_assigns(&mut conn, c.id, counted_from).await?;
		let changes = calendars::changes(&mut conn, c.id).await?;
		let members = calendars::members(&mut conn, c.id).await?;
		let ranked = ordered(&members, &by_worker, total, &c.settings.routing);
		let weeks = periods(&tz, counted_from, now, false);
		let months = periods(&tz, counted_from, now, true);
		let mut exploration: Vec<ExploredMonth> = months
			.iter()
			.map(|m| ExploredMonth {
				month: *m,
				picks: 0,
				explored: BTreeMap::new(),
				given_up_millicents: 0,
			})
			.collect();
		for m in &made {
			let e = &mut exploration[period_of(&months, &tz, m.at)];
			e.picks += 1;
			if m.why.mode == Mode::Explore {
				*e.explored.entry(m.worker).or_default() += 1;
				e.given_up_millicents += m.why.given_up(m.worker);
			}
		}
		let mut workers = Vec::with_capacity(members.len());
		for (scored, rank) in ranked {
			let w = scored.worker_id;
			let member = members.iter().find(|m| m.worker == w).expect("ranked from the members").clone();
			let name = calendars::worker_by_id(&mut conn, w)
				.await?
				.ok_or_else(|| eyre::eyre!("calendar {calendar} names worker {w}, who is not there"))?
				.name;
			let theirs = || counted.iter().filter(move |n| n.worker == w);
			let count = |f: &dyn Fn(&Counted) -> bool| u32::try_from(theirs().filter(|n| f(n)).count()).expect("a window's assignments fit");
			let explored = theirs().filter(|n| n.mode == Some(Mode::Explore)).fold(Record::default(), |a, n| {
				a + Record {
					assignments: 1,
					value: n.commission,
				}
			});
			let mut shares = Shares::default();
			let mut by_week: Vec<(Date, Shares)> = weeks.iter().map(|d| (*d, Shares::default())).collect();
			for m in &made {
				shares.add(m, w);
				by_week[period_of(&weeks, &tz, m.at)].1.add(m, w);
			}
			let record = Record {
				assignments: scored.assignments,
				value: scored.value,
			};
			workers.push(WorkerStanding {
				name,
				scored,
				rank,
				measured_millicents: record.mean_millicents(),
				own_ppm: record.own_ppm(c.settings.routing.prior_assignments),
				done: count(&|n| n.status == BookingStatus::Done),
				no_show: count(&|n| n.status == BookingStatus::NoShow),
				open: count(&|n| n.status == BookingStatus::Booked),
				paid: count(&|n| n.paid),
				done_unpaid: count(&|n| n.status == BookingStatus::Done && !n.paid),
				billed: theirs().map(|n| n.billed).sum(),
				rates: Rates::of(theirs()),
				explored,
				shares,
				weeks: by_week,
				operator_assigns: u32::try_from(assigns.iter().filter(|a| **a == w).count()).expect("a window's assignments fit"),
				member,
			});
		}
		let done_unpaid = counted.iter().filter(|n| n.status == BookingStatus::Done && !n.paid).count();
		Ok(Standing {
			counted_from,
			counted_to,
			total,
			mean_millicents: total.mean_millicents(),
			rates: Rates::of(counted.iter()),
			done_unpaid_per_worker_milli: (!by_worker.is_empty()).then(|| u32::try_from(1000 * done_unpaid / by_worker.len()).expect("a window's assignments fit")),
			picks: u32::try_from(made.len()).expect("a window's picks fit"),
			revision: Revision {
				n: u32::try_from(changes.iter().filter(|ch| ch.kind == "create" || ch.kind == "set").count()).expect("a calendar's revisions fit"),
				by: c.updated_by.clone(),
				at: c.updated_at,
			},
			markers: markers(&changes, counted_from)?,
			exploration,
			workers,
			calendar: c,
		})
	}

	/// The worker `sub` signed in as, and each calendar of theirs as routing stands now, its
	/// workers narrowed to them; `None`: no worker has signed in as `sub`.
	pub async fn own_standing(&self, sub: uuid::Uuid, now: Timestamp) -> Result<Option<(StoredWorker, Vec<Standing>)>, CalendarError> {
		let (worker, theirs) = {
			let mut conn = self.store.pool().acquire().await.wrap_err("a connection")?;
			let Some(worker) = calendars::worker_by_sub(&mut conn, sub).await? else { return Ok(None) };
			let mut theirs = Vec::new();
			for c in calendars::calendars(&mut conn, None).await? {
				if calendars::members(&mut conn, c.id).await?.iter().any(|m| m.worker == worker.id) {
					theirs.push(c.id);
				}
			}
			(worker, theirs)
		};
		let mut out = Vec::with_capacity(theirs.len());
		for id in theirs {
			let mut s = self.standing(id, now).await?;
			s.workers.retain(|w| w.member.worker == worker.id);
			assert_eq!(s.workers.len(), 1, "worker {} was listed a member of calendar {id}", worker.id);
			out.push(s);
		}
		Ok(Some((worker, out)))
	}

	/// Who a request from `area` (`None`: one that said none) at `start` would go to now, and the
	/// chance each eligible worker would have; with `what_if`, a worker given another priority:
	/// what the window's picks would have implied, and this one's ranking.
	pub async fn preview(&self, calendar: i64, start: Timestamp, area: Option<PostalCode>, what_if: Option<(i64, u32)>, now: Timestamp) -> Result<Preview, CalendarError> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection")?;
		let c = live(calendars::calendar(&mut conn, calendar).await?)?;
		let g = grid(&c)?;
		let eligible = eligible(&mut conn, &c, area.as_ref(), start, now).await?;
		let refused = g.check_start(start, now).err().or_else(|| eligible.refusal());
		let what_if = match what_if {
			None => None,
			Some((worker, priority_bp)) => {
				if let Err(why) = check_priority(priority_bp) {
					return Err(CalendarError::Invalid(FieldErrors::from([("priority_bp".to_owned(), why.0)])));
				}
				if !calendars::members(&mut conn, c.id).await?.iter().any(|m| m.worker == worker) {
					return Err(CalendarError::Invalid(FieldErrors::from([(
						"worker_id".to_owned(),
						"is not a worker of the calendar".to_owned(),
					)])));
				}
				let mut implied_ppm: BTreeMap<i64, (u64, u64)> = BTreeMap::new();
				for m in picks::picks(&mut conn, c.id, counted_window(&c, now).0).await? {
					for s in &m.why.candidates {
						implied_ppm.entry(s.worker_id).or_default().0 += u64::from(s.p_ppm);
					}
					for s in m.why.with_priority(worker, priority_bp) {
						implied_ppm.entry(s.worker_id).or_default().1 += u64::from(s.p_ppm);
					}
				}
				let candidates = eligible.ranking.clone().map(|r| r.with_priority(worker, priority_bp)).unwrap_or_default();
				Some(WhatIf {
					worker,
					priority_bp,
					implied_ppm,
					candidates,
				})
			}
		};
		Ok(Preview {
			start,
			end: g.end(start),
			area,
			refused,
			eligible,
			what_if,
		})
	}

	/// The picks of a calendar's window that chose `worker`, each with its lead's outcome, and their
	/// ev and score at each pick they were a candidate of; when they joined, and where they stand
	/// in each of their calendars (with `gmbs`, those holding a place linked to one of them).
	pub async fn worker_picks(&self, calendar: i64, worker: i64, gmbs: Option<&[i64]>, now: Timestamp) -> Result<WorkerPicks, CalendarError> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection")?;
		let c = live(calendars::calendar(&mut conn, calendar).await?)?;
		if !calendars::members(&mut conn, c.id).await?.iter().any(|m| m.worker == worker) {
			return Err(CalendarError::NotFound);
		}
		let from = counted_window(&c, now).0;
		let series = picks::picks(&mut conn, c.id, from)
			.await?
			.into_iter()
			.filter_map(|m| {
				m.why.candidates.iter().find(|s| s.worker_id == worker).map(|s| EvPoint {
					at: m.at,
					ev_millicents: s.ev_millicents,
					score_millicents: s.score_millicents,
					measured_millicents: Record {
						assignments: s.assignments,
						value: s.value,
					}
					.mean_millicents(),
				})
			})
			.collect();
		let mut memberships = Vec::new();
		for other in calendars::calendars(&mut conn, gmbs).await? {
			let members = calendars::members(&mut conn, other.id).await?;
			if !members.iter().any(|m| m.worker == worker) {
				continue;
			}
			let (_, by_worker, total) = records(&mut conn, &other, now).await?;
			let rank = ordered(&members, &by_worker, total, &other.settings.routing)
				.into_iter()
				.find(|(s, _)| s.worker_id == worker)
				.expect("ranked from the members")
				.1;
			memberships.push(Membership {
				calendar: other.id,
				name: other.name,
				rank,
				routed: members.iter().filter(|m| m.active).count(),
			});
		}
		Ok(WorkerPicks {
			maturity_days: c.settings.routing.maturity_days,
			joined_at: calendars::joined_at(&mut conn, c.id, worker).await?,
			memberships,
			picks: picks::outcomes(&mut conn, c.id, worker, &c.settings.routing.currency, from).await?,
			series,
		})
	}
}
