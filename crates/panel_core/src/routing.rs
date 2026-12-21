//! Who of a calendar's workers free at a start gets a request: coverage first (a worker serves the
//! postal codes they said, or `all`), then a score — the operator's priority times the
//! commission a worker's matured assignments brought, shrunk toward the calendar's mean — and a
//! share drawn at random among the eligible, so every worker keeps being measured. The draw comes
//! in as an argument; what is picked, and why, is what the panel journals.
//!
//! ```text
//! ev    = (v·N + k·V) / ((n + k)·N)      n, v: the worker's assignments and commission; N, V: the
//!                                        calendar's; k: prior_assignments. N = 0: every ev is 0
//! score = ev · priority_bp / 10 000      exploit: the highest, then the fewest that day, then the lowest id
//! p     = (1 − ε)·[exploit] + ε / n      ε = explore_bp / 10 000, n the eligible
//! ```

use serde::{Deserialize, Serialize};

use crate::{Invalid, fact::Currency, place::FieldErrors};

pub const LIMITS: Limits = Limits {
	postal_code: "^[0-9]{5}$",
	max_codes: 500,
	max_priority_bp: 100_000,
	max_window_days: 366,
	max_prior_assignments: 1000,
};

/// Basis points: 10 000 is the whole.
pub const WHOLE_BP: u32 = 10_000;

/// Parts per million of a probability.
/// The largest draw: a JSON number holds every integer up to it exactly, in any reader.
pub const MAX_DRAW: i64 = (1 << 53) - 1;

pub const WHOLE_PPM: u32 = 1_000_000;

/// What routing may say.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Limits {
	/// [`PostalCode`].
	pub postal_code: &'static str,
	/// Postal codes one worker covers in one calendar.
	pub max_codes: usize,
	/// 10×.
	pub max_priority_bp: u32,
	pub max_window_days: u32,
	pub max_prior_assignments: u32,
}

checked_str! {
	/// A postal code: five digits. shortcut: France's and the US' shape only; a country with
	/// another one widens the rule (an extension: it accepts more).
	pub struct PostalCode, pattern = "^[0-9]{5}$", example = "63000", refused = "is not a postal code of five digits",
	|s| s.len() == 5 && s.bytes().all(|b| b.is_ascii_digit())
}

/// The areas a worker serves in a calendar.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(untagged)]
pub enum Coverage {
	/// Every area of the calendar, and a lead whose area is unknown.
	All(Everywhere),
	/// These postal codes only; none: no request reaches them.
	Codes(Vec<PostalCode>),
}
impl Coverage {
	/// Its codes at most [`Limits::max_codes`], each once.
	pub fn check(&self) -> FieldErrors {
		let mut bad = FieldErrors::new();
		if let Self::Codes(codes) = self {
			if codes.len() > LIMITS.max_codes {
				bad.insert("coverage".into(), format!("has more than {} postal codes", LIMITS.max_codes));
			}
			for (i, c) in codes.iter().enumerate() {
				if codes[..i].contains(c) {
					bad.insert(format!("coverage[{i}]"), "is named twice".into());
				}
			}
		}
		bad
	}

	/// Whether a lead in `area` (`None`: unknown) reaches this worker.
	pub fn covers(&self, area: Option<&PostalCode>) -> bool {
		match (self, area) {
			(Self::All(_), _) => true,
			(Self::Codes(codes), Some(a)) => codes.contains(a),
			(Self::Codes(_), None) => false,
		}
	}
}

/// The word that says everywhere.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, schemars::JsonSchema)]
pub enum Everywhere {
	#[serde(rename = "all")]
	All,
}

/// How a calendar routes its requests. Every field is said: there is no default.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "RoutingSettings")]
pub struct Routing {
	/// The share of picks drawn at random among the eligible, in basis points (0–10 000).
	pub explore_bp: u32,
	/// The assignments counted: those whose slot started within this many days (1–366).
	pub window_days: u32,
	/// An assignment counts once its slot started this many days ago (0 to `window_days`): the
	/// payments trail the job.
	pub maturity_days: u32,
	/// How many of the calendar's average assignments a worker's own record is weighed against
	/// (1–1000): a new worker starts at the calendar's mean.
	pub prior_assignments: u32,
	/// ISO 4217: the commission counted. A payment in another on a counted lead is refused, not
	/// left out.
	pub currency: String,
}

impl Routing {
	/// Every field out of its bounds, by its path below `prefix`.
	pub fn check(&self, prefix: &str) -> FieldErrors {
		let mut bad = FieldErrors::new();
		let l = LIMITS;
		let mut within = |field: &str, v: u32, min: u32, max: u32| {
			if !(min..=max).contains(&v) {
				bad.insert(format!("{prefix}{field}"), format!("must be {min} to {max}"));
			}
		};
		within("explore_bp", self.explore_bp, 0, WHOLE_BP);
		within("window_days", self.window_days, 1, l.max_window_days);
		within("maturity_days", self.maturity_days, 0, self.window_days.min(l.max_window_days));
		within("prior_assignments", self.prior_assignments, 1, l.max_prior_assignments);
		if let Err(e) = Currency::parse(&format!("{prefix}currency"), &self.currency) {
			bad.insert(format!("{prefix}currency"), e.0);
		}
		bad
	}
}

/// A worker's priority: 0 to [`Limits::max_priority_bp`], 10 000 being 1×. Zero: reached by the
/// random share alone.
pub fn check_priority(bp: u32) -> Result<(), Invalid> {
	if bp > LIMITS.max_priority_bp {
		return Err(Invalid::new(format!("must be 0 to {}", LIMITS.max_priority_bp)));
	}
	Ok(())
}

/// Matured assignments and the commission they brought, in the calendar's currency.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Record {
	pub assignments: i64,
	pub value: i64,
}

impl Record {
	/// Their commission per assignment, in thousandths of a minor unit; `None`: none counted.
	pub fn mean_millicents(self) -> Option<i64> {
		(self.assignments > 0).then(|| i64::try_from(1000 * i128::from(self.value) / i128::from(self.assignments)).expect("a mean commission fits"))
	}

	/// The weight of this record in an ev against `prior_assignments` of the calendar's mean:
	/// n / (n + k), in millionths.
	pub fn own_ppm(self, prior_assignments: u32) -> u32 {
		assert!(prior_assignments > 0, "prior_assignments checked on save");
		let n = i128::from(self.assignments);
		u32::try_from(n * i128::from(WHOLE_PPM) / (n + i128::from(prior_assignments))).expect("at most a whole")
	}
}

impl std::ops::Add for Record {
	type Output = Self;

	fn add(self, o: Self) -> Self {
		Self {
			assignments: self.assignments + o.assignments,
			value: self.value + o.value,
		}
	}
}

/// A worker free at the start and covering the lead's area.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Candidate {
	pub worker: i64,
	pub priority_bp: u32,
	/// Their appointments that local day, in every calendar.
	pub day_load: u32,
	pub record: Record,
}

/// A candidate as ranked.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "RoutingCandidate")]
pub struct Scored {
	pub worker_id: i64,
	pub assignments: i64,
	pub value: i64,
	/// Expected commission of one assignment, in thousandths of the currency's minor unit.
	pub ev_millicents: i64,
	pub priority_bp: u32,
	pub score_millicents: i64,
	pub day_load: u32,
	/// The chance this pick gives them, rounded down.
	pub p_ppm: u32,
}

vocabulary! {
	/// How a worker was picked.
	pub enum Mode, "mode is not one of exploit, explore" {
		/// The highest score.
		Exploit => "exploit",
		/// Drawn at random among the eligible.
		Explore => "explore",
	}
}

/// The eligible of one request, ranked: the first is the exploit pick.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Ranking {
	pub scored: Vec<Scored>,
	pub explore_bp: u32,
}
impl Ranking {
	/// The same ranked again had `worker` had `priority_bp`.
	pub fn with_priority(mut self, worker: i64, priority_bp: u32) -> Vec<Scored> {
		for s in self.scored.iter_mut().filter(|s| s.worker_id == worker) {
			s.priority_bp = priority_bp;
			s.score_millicents = score(s.ev_millicents, priority_bp);
		}
		order(&mut self.scored, self.explore_bp);
		self.scored
	}

	/// Who `draw` gives the request to: under `explore_bp` of draws, one of the eligible at
	/// random (by worker id), else the first.
	pub fn pick(&self, draw: u64) -> (i64, Mode) {
		if draw % u64::from(WHOLE_BP) < u64::from(self.explore_bp) {
			let mut ids: Vec<i64> = self.scored.iter().map(|s| s.worker_id).collect();
			ids.sort_unstable();
			let n = u64::try_from(ids.len()).expect("a calendar's members fit");
			let i = usize::try_from((draw / u64::from(WHOLE_BP)) % n).expect("an index below the members");
			(ids[i], Mode::Explore)
		} else {
			(self.scored[0].worker_id, Mode::Exploit)
		}
	}
}

/// Ranks `candidates` (at least one) against the calendar's `total` record.
pub fn rank(candidates: &[Candidate], total: Record, routing: &Routing) -> Ranking {
	assert!(!candidates.is_empty(), "a ranking needs someone to rank");
	assert!(routing.explore_bp <= WHOLE_BP, "explore_bp checked on save");
	let k = i128::from(routing.prior_assignments);
	let (n_all, v_all) = (i128::from(total.assignments), i128::from(total.value));
	let ev = |r: Record| -> i64 {
		if n_all == 0 {
			return 0;
		}
		let (n, v) = (i128::from(r.assignments), i128::from(r.value));
		i64::try_from(1000 * (v * n_all + k * v_all) / ((n + k) * n_all)).expect("a mean commission fits")
	};
	let mut scored: Vec<Scored> = candidates
		.iter()
		.map(|c| {
			let ev_millicents = ev(c.record);
			Scored {
				worker_id: c.worker,
				assignments: c.record.assignments,
				value: c.record.value,
				ev_millicents,
				priority_bp: c.priority_bp,
				score_millicents: score(ev_millicents, c.priority_bp),
				day_load: c.day_load,
				p_ppm: 0,
			}
		})
		.collect();
	order(&mut scored, routing.explore_bp);
	Ranking {
		scored,
		explore_bp: routing.explore_bp,
	}
}

/// Why a worker was given a request, as the panel journals it on its `booking.assigned`: what it
/// ranked, the draw, and who it left out. Read back, never recomputed.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "RoutingPick")]
pub struct Why {
	pub calendar_id: i64,
	/// The lead's postal code; `None`: it said none.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub area: Option<PostalCode>,
	pub mode: Mode,
	/// 0 to [`MAX_DRAW`].
	pub draw: i64,
	pub explore_bp: u32,
	pub prior_assignments: u32,
	pub currency: String,
	/// The calendar's record the evs were weighed against.
	pub calendar_assignments: i64,
	pub calendar_value: i64,
	/// Ranked: the first is the exploit pick.
	pub candidates: Vec<Scored>,
	pub excluded: Vec<Out>,
}
impl Why {
	/// Its candidates as they would have ranked had `worker` had `priority_bp`: the same evs and
	/// day loads, as journaled.
	pub fn with_priority(&self, worker: i64, priority_bp: u32) -> Vec<Scored> {
		Ranking {
			scored: self.candidates.clone(),
			explore_bp: self.explore_bp,
		}
		.with_priority(worker, priority_bp)
	}

	/// What the random share cost this pick: the first's ev less the chosen's, in thousandths of a
	/// minor unit; 0 for an exploit pick.
	pub fn given_up(&self, worker: i64) -> i64 {
		let chosen = self.candidates.iter().find(|c| c.worker_id == worker).expect("a checked why names its worker");
		self.candidates[0].ev_millicents - chosen.ev_millicents
	}

	/// Its words and shapes, and that `worker` is among its candidates (the exploit pick when
	/// `mode` says so).
	pub fn check(&self, worker: i64) -> Result<(), Invalid> {
		let bad = |why: &str| Err(Invalid::new(format!("properties.routing.{why}")));
		if !(0..=MAX_DRAW).contains(&self.draw) {
			return bad("draw is not 0 to 2^53 - 1");
		}
		if self.explore_bp > WHOLE_BP {
			return bad("explore_bp is above 10000");
		}
		Currency::parse("properties.routing.currency", &self.currency)?;
		match self.candidates.iter().position(|c| c.worker_id == worker) {
			None => bad("candidates do not name properties.worker_id"),
			Some(i) if i > 0 && self.mode == Mode::Exploit => bad("candidates do not rank properties.worker_id first for an exploit pick"),
			Some(_) => Ok(()),
		}
	}
}

/// A member of the calendar who was not eligible, and why.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "RoutingExcluded")]
pub struct Out {
	pub worker_id: i64,
	pub why: Excluded,
}

/// What a change of a calendar moved, before or after it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(untagged)]
#[schemars(rename = "RoutingSetting")]
pub enum Setting {
	Routing(Box<Routing>),
	Active(bool),
	Coverage(Coverage),
	Priority(u32),
}

/// Sorts the scored into the exploit order and gives each its chance.
fn order(scored: &mut [Scored], explore_bp: u32) {
	scored.sort_by_key(|s| (std::cmp::Reverse(s.score_millicents), s.day_load, s.worker_id));
	let n = u64::try_from(scored.len()).expect("a calendar's members fit");
	let share = u64::from(explore_bp) * 100 / n;
	for (i, s) in scored.iter_mut().enumerate() {
		let exploit = if i == 0 { u64::from(WHOLE_BP - explore_bp) * 100 } else { 0 };
		s.p_ppm = u32::try_from(exploit + share).expect("at most a whole");
	}
}

fn score(ev_millicents: i64, priority_bp: u32) -> i64 {
	i64::try_from(i128::from(ev_millicents) * i128::from(priority_bp) / i128::from(WHOLE_BP)).expect("a score fits")
}

vocabulary! {
	/// What a change of a calendar changed for its routing.
	pub enum Changed, "changed is not one of settings, joined, active, coverage, priority" {
		Settings => "settings",
		Joined => "joined",
		Active => "active",
		Coverage => "coverage",
		Priority => "priority",
	}
}

vocabulary! {
	/// Why a member of the calendar was not among the eligible.
	pub enum Excluded, "why is not one of inactive, not_covering, not_free" {
		Inactive => "inactive",
		NotCovering => "not_covering",
		NotFree => "not_free",
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn routing(explore_bp: u32) -> Routing {
		Routing {
			explore_bp,
			window_days: 90,
			maturity_days: 14,
			prior_assignments: 5,
			currency: "EUR".into(),
		}
	}

	fn cand(worker: i64, priority_bp: u32, day_load: u32, assignments: i64, value: i64) -> Candidate {
		Candidate {
			worker,
			priority_bp,
			day_load,
			record: Record { assignments, value },
		}
	}

	#[test]
	fn with_nothing_measured_the_load_and_the_id_decide() {
		let r = rank(&[cand(2, 10_000, 1, 0, 0), cand(3, 10_000, 0, 0, 0), cand(1, 10_000, 1, 0, 0)], Record::default(), &routing(0));
		assert_eq!(r.scored.iter().map(|s| s.worker_id).collect::<Vec<_>>(), [3, 1, 2]);
		assert_eq!(r.pick(0), (3, Mode::Exploit));
		assert_eq!(r.scored[0].p_ppm, WHOLE_PPM);
	}

	#[test]
	fn a_new_worker_sits_at_the_calendars_mean() {
		let total = Record { assignments: 10, value: 10_000 };
		let r = rank(&[cand(1, 10_000, 0, 0, 0), cand(2, 10_000, 0, 1, 5_000)], total, &routing(0));
		let ev = |w| r.scored.iter().find(|s| s.worker_id == w).unwrap().ev_millicents;
		assert_eq!(ev(1), 1_000_000, "1000 cents each, the mean");
		assert_eq!(ev(2), 1_000 * (5_000 * 10 + 5 * 10_000) / (6 * 10), "one lucky job moves them a sixth of the way");
		assert_eq!(r.scored[0].worker_id, 2);
	}

	#[test]
	fn priority_multiplies() {
		let total = Record { assignments: 10, value: 10_000 };
		let r = rank(&[cand(1, 30_000, 0, 5, 3_000), cand(2, 10_000, 0, 5, 7_000)], total, &routing(0));
		assert_eq!(r.scored[0].worker_id, 1);
		assert_eq!(r.scored[1].score_millicents, r.scored[1].ev_millicents);
	}

	#[test]
	fn the_random_share_is_uniform_and_said() {
		let r = rank(&[cand(5, 10_000, 0, 0, 0), cand(7, 10_000, 3, 0, 0)], Record::default(), &routing(2_000));
		assert_eq!(r.scored.iter().map(|s| s.p_ppm).collect::<Vec<_>>(), [900_000, 100_000]);
		assert_eq!(r.pick(1_999), (5, Mode::Explore));
		assert_eq!(r.pick(11_999), (7, Mode::Explore));
		assert_eq!(r.pick(2_000), (5, Mode::Exploit));
	}

	#[test]
	fn coverage() {
		let code = PostalCode::parse("63400").unwrap();
		assert!(Coverage::All(Everywhere::All).covers(None));
		assert!(Coverage::Codes(vec![code.clone()]).covers(Some(&code)));
		assert!(!Coverage::Codes(vec![code.clone()]).covers(None));
		assert!(!Coverage::Codes(vec![]).covers(Some(&code)));
		assert_eq!(Coverage::Codes(vec![code.clone(), code]).check().keys().collect::<Vec<_>>(), ["coverage[1]"]);
		assert_eq!(serde_json::from_str::<Coverage>(r#""all""#).unwrap(), Coverage::All(Everywhere::All));
		assert!(serde_json::from_str::<Coverage>(r#""any""#).is_err());
		assert!(serde_json::from_str::<Coverage>(r#"["6300"]"#).is_err());
	}

	#[test]
	fn settings_are_bounded() {
		let mut r = routing(10_001);
		r.maturity_days = 91;
		r.currency = "eur".into();
		assert_eq!(
			r.check("routing.").keys().map(String::as_str).collect::<Vec<_>>(),
			["routing.currency", "routing.explore_bp", "routing.maturity_days"]
		);
	}
}
