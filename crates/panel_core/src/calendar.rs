//! A calendar — a brand's set of places, the category in a city cluster — and its workers' time,
//! without I/O: its settings checked, the grid of starts in its time zone, whether a worker is
//! free at a start and who gets it, and the free starts of its days. The time zone comes in
//! resolved; `now` is an argument.
//!
//! A start is on the grid when its wall-clock minute since the local midnight is a multiple of
//! the step; a local time the clocks skip is no start, and one they repeat is its earlier
//! instant. A worker is free at a start when one row of their weekly hours holds the slot and
//! its buffer, `[start, start + duration + buffer]`, on its local day; no time off overlaps it;
//! and none of their appointments, each with the buffer after it, does.

use jiff::{
	SignedDuration, Timestamp,
	civil::{Date, Time},
	tz::{AmbiguousOffset, TimeZone},
};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{
	booking::Rejection,
	fact::Currency,
	place::{DayOfWeek, FieldErrors, OpeningHours},
};

pub const LIMITS: Limits = Limits {
	max_name: 80,
	min_minutes: 5,
	max_duration_minutes: 720,
	max_step_minutes: 720,
	max_buffer_minutes: 240,
	max_notice_minutes: 43_200,
	max_horizon_days: 366,
	max_prepay_cents: 10_000_000_000,
	max_time_off: 100,
	max_slot_days: 31,
	hold_minutes: 15,
};

/// What a calendar may say.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Limits {
	pub max_name: usize,
	/// The shortest slot and step.
	pub min_minutes: u32,
	pub max_duration_minutes: u32,
	pub max_step_minutes: u32,
	pub max_buffer_minutes: u32,
	/// A month.
	pub max_notice_minutes: u32,
	pub max_horizon_days: u32,
	pub max_prepay_cents: i64,
	/// Rows of a worker's time off in one calendar.
	pub max_time_off: usize,
	/// The days one read of the free starts spans.
	pub max_slot_days: u32,
	/// How long a slot waiting for its deposit is held.
	pub hold_minutes: i64,
}

/// A deposit asked before a slot is booked: integer minor units of the currency.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, TS, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Prepay {
	#[ts(type = "number")]
	pub amount_cents: i64,
	/// ISO 4217.
	pub currency: String,
}

/// How a calendar's slots are cut and offered. Every field is said: there is no default.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
	rename = "CalendarSettings",
	extend("required" = ["duration_minutes", "step_minutes", "buffer_minutes", "notice_minutes", "horizon_days", "prepay"])
)] // `#[schemars(required)]` on an Option drops its null
pub struct Settings {
	/// One appointment.
	pub duration_minutes: u32,
	/// Between two starts, from the local midnight.
	pub step_minutes: u32,
	/// Kept free after each appointment.
	pub buffer_minutes: u32,
	/// The soonest a start may be after now.
	pub notice_minutes: u32,
	/// The days offered: today and the `horizon_days - 1` after it, local.
	pub horizon_days: u32,
	/// Null: booked at once.
	#[serde(deserialize_with = "Option::deserialize")]
	pub prepay: Option<Prepay>,
}

impl Settings {
	/// Every field out of its bounds, by its path below the settings.
	pub fn check(&self) -> FieldErrors {
		let mut bad = FieldErrors::new();
		let l = LIMITS;
		let mut within = |field: &str, v: u32, min: u32, max: u32| {
			if !(min..=max).contains(&v) {
				bad.insert(field.to_owned(), format!("must be {min} to {max}"));
			}
		};
		within("duration_minutes", self.duration_minutes, l.min_minutes, l.max_duration_minutes);
		within("step_minutes", self.step_minutes, l.min_minutes, l.max_step_minutes);
		within("buffer_minutes", self.buffer_minutes, 0, l.max_buffer_minutes);
		within("notice_minutes", self.notice_minutes, 0, l.max_notice_minutes);
		within("horizon_days", self.horizon_days, 1, l.max_horizon_days);
		if let Some(p) = &self.prepay {
			if !(1..=l.max_prepay_cents).contains(&p.amount_cents) {
				bad.insert("prepay.amount_cents".into(), format!("must be 1 to {}", l.max_prepay_cents));
			}
			if let Err(e) = Currency::parse("prepay.currency", &p.currency) {
				bad.insert("prepay.currency".into(), e.0);
			}
		}
		bad
	}

	fn duration(&self) -> SignedDuration {
		SignedDuration::from_mins(i64::from(self.duration_minutes))
	}

	fn buffer(&self) -> SignedDuration {
		SignedDuration::from_mins(i64::from(self.buffer_minutes))
	}
}

/// A calendar's name: one line of 1 to [`Limits::max_name`] characters, trimmed.
pub fn check_name(name: &str) -> Result<String, String> {
	let name = name.trim();
	if name.is_empty() || name.chars().count() > LIMITS.max_name || name.chars().any(char::is_control) {
		return Err(format!("must be one line of 1 to {} characters", LIMITS.max_name));
	}
	Ok(name.to_owned())
}

/// A span a worker does not work, as instants: a time zone's days are the screen's to draw.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TimeOff {
	pub from: Timestamp,
	/// After `from`.
	pub to: Timestamp,
}

/// A worker's time off: at most [`Limits::max_time_off`] rows, each ending after it starts.
pub fn check_time_off(rows: &[TimeOff]) -> FieldErrors {
	let mut bad = FieldErrors::new();
	if rows.len() > LIMITS.max_time_off {
		bad.insert("time_off".into(), format!("has more than {} rows", LIMITS.max_time_off));
	}
	for (i, r) in rows.iter().enumerate() {
		if r.to <= r.from {
			bad.insert(format!("time_off[{i}].to"), "must be after from".into());
		}
	}
	bad
}

/// A worker as one calendar has them.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Member {
	pub worker: i64,
	pub hours: Vec<OpeningHours>,
	pub time_off: Vec<TimeOff>,
}

/// An appointment a worker has, in any calendar: its slot without the buffer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Busy {
	pub worker: i64,
	pub start: Timestamp,
	pub end: Timestamp,
}

/// The free starts of a calendar's days, as a landing reads them.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, TS, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Slots {
	/// IANA: what `date` and `starts` are local to.
	pub time_zone: String,
	pub duration_minutes: u32,
	/// The deposit a slot waits for; null: booked at once.
	pub prepay: Option<Prepay>,
	pub days: Vec<SlotDay>,
}

/// A day's free starts, `HH:MM`, in order; none on a day past the horizon or all taken.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, TS, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SlotDay {
	/// `YYYY-MM-DD`.
	pub date: String,
	pub starts: Vec<String>,
}

/// A local day's free starts, in order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FreeDay {
	pub date: Date,
	pub starts: Vec<FreeStart>,
}

/// A start some member is free at, and who.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FreeStart {
	/// `HH:MM`, local.
	pub time: String,
	pub at: Timestamp,
	/// The members free then, in the members' order.
	pub workers: Vec<i64>,
}

/// A calendar's time: its zone and its settings.
#[derive(Clone, Debug)]
pub struct Grid {
	pub tz: TimeZone,
	pub settings: Settings,
}

impl Grid {
	/// When a slot starting at `start` ends.
	pub fn end(&self, start: Timestamp) -> Timestamp {
		start + self.settings.duration()
	}

	/// Whether `start` may be asked for at `now`: on the grid, no sooner than the notice, within
	/// the horizon.
	pub fn check_start(&self, start: Timestamp, now: Timestamp) -> Result<(), Rejection> {
		let z = start.to_zoned(self.tz.clone());
		let minute = minute_of(z.time());
		let on_grid = z.time().second() == 0 && z.time().subsec_nanosecond() == 0 && minute % self.settings.step_minutes as i32 == 0 && start_of(&self.tz, z.date(), minute) == Some(start);
		if !on_grid {
			return Err(Rejection::SlotOffGrid);
		}
		let notice = SignedDuration::from_mins(i64::from(self.settings.notice_minutes));
		if start < now + notice || z.date() > self.last_day(now) {
			return Err(Rejection::SlotOutOfRange);
		}
		Ok(())
	}

	/// Whether `member` is free for a slot at `start`, among `busy` (theirs and others').
	pub fn is_free(&self, member: &Member, busy: &[Busy], start: Timestamp) -> bool {
		let until = self.end(start) + self.settings.buffer();
		let (from, to) = (start.to_zoned(self.tz.clone()), until.to_zoned(self.tz.clone()));
		if from.date() != to.date() {
			return false;
		}
		let day = DayOfWeek::ALL[from.date().weekday().to_monday_zero_offset() as usize];
		let (opens, closes) = (minute_of(from.time()), minute_of(to.time()));
		let in_hours = member.hours.iter().any(|h| h.days.contains(&day) && hh_mm(&h.opens) <= opens && closes <= hh_mm(&h.closes));
		let off = member.time_off.iter().any(|o| o.from < until && start < o.to);
		let taken = busy.iter().any(|b| b.worker == member.worker && b.start < until && start < b.end + self.settings.buffer());
		in_hours && !off && !taken
	}

	/// Who gets a slot at `start`: of the members free then, the one with the fewest
	/// appointments that local day, then the lowest worker id. `None`: nobody is free.
	pub fn pick(&self, members: &[Member], busy: &[Busy], start: Timestamp) -> Option<i64> {
		let day = start.to_zoned(self.tz.clone()).date();
		let that_day = |w: i64| busy.iter().filter(|b| b.worker == w && b.start.to_zoned(self.tz.clone()).date() == day).count();
		members
			.iter()
			.filter(|m| self.is_free(m, busy, start))
			.min_by_key(|m| (that_day(m.worker), m.worker))
			.map(|m| m.worker)
	}

	/// The free starts of `days` local days from `from`, as of `now`: a start some member is free
	/// at, no sooner than the notice; none past the horizon or before today.
	pub fn free(&self, members: &[Member], busy: &[Busy], now: Timestamp, from: Date, days: u32) -> Vec<FreeDay> {
		let today = now.to_zoned(self.tz.clone()).date();
		let last = self.last_day(now);
		let soonest = now + SignedDuration::from_mins(i64::from(self.settings.notice_minutes));
		let step = usize::try_from(self.settings.step_minutes).expect("checked to 720 at most");
		(0..days)
			.map_while(|i| from.checked_add(jiff::Span::new().days(i64::from(i))).ok())
			.map(|date| {
				let starts = if date < today || date > last {
					Vec::new()
				} else {
					(0..24 * 60)
						.step_by(step)
						.filter_map(|m| start_of(&self.tz, date, m).map(|t| (m, t)))
						.filter(|(_, t)| *t >= soonest)
						.filter_map(|(m, at)| {
							let workers: Vec<i64> = members.iter().filter(|mm| self.is_free(mm, busy, at)).map(|mm| mm.worker).collect();
							(!workers.is_empty()).then(|| FreeStart {
								time: format!("{:02}:{:02}", m / 60, m % 60),
								at,
								workers,
							})
						})
						.collect()
				};
				FreeDay { date, starts }
			})
			.collect()
	}

	/// The last local day offered.
	fn last_day(&self, now: Timestamp) -> Date {
		let today = now.to_zoned(self.tz.clone()).date();
		today.checked_add(jiff::Span::new().days(i64::from(self.settings.horizon_days) - 1)).unwrap_or(Date::MAX)
	}
}

/// The instant of `time` (`HH:MM`) on `date` in `tz`: `None` for a time the clocks skip (or
/// not `HH:MM`); the earlier of a time they repeat. `@evinvest/sites-contract`'s `startAtOf`
/// reads the same (`contracts/vectors/booking/start-at.json`).
pub fn start_at(tz: &TimeZone, date: Date, time: &str) -> Option<Timestamp> {
	let b = time.as_bytes();
	let ok = b.len() == 5 && b[2] == b':' && b.iter().enumerate().all(|(i, c)| i == 2 || c.is_ascii_digit());
	let minute = ok.then(|| hh_mm(time)).filter(|m| (0..24 * 60).contains(m) && i32::from(b[3] - b'0') < 6)?;
	start_of(tz, date, minute)
}

fn start_of(tz: &TimeZone, date: Date, minute: i32) -> Option<Timestamp> {
	let at = date.at(i8::try_from(minute / 60).ok()?, i8::try_from(minute % 60).ok()?, 0, 0);
	let amb = tz.to_ambiguous_timestamp(at);
	match amb.offset() {
		AmbiguousOffset::Gap { .. } => None,
		AmbiguousOffset::Unambiguous { .. } | AmbiguousOffset::Fold { .. } => amb.earlier().ok(),
	}
}

fn minute_of(t: Time) -> i32 {
	i32::from(t.hour()) * 60 + i32::from(t.minute())
}

/// `HH:MM` as minutes since midnight; the caller checked the shape.
fn hh_mm(s: &str) -> i32 {
	let n = |r: std::ops::Range<usize>| s.get(r).and_then(|d| d.parse::<i32>().ok()).expect("HH:MM, checked");
	n(0..2) * 60 + n(3..5)
}
