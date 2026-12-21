//! What the conductor's Telegram tells of the sites (docs/ARCHITECTURE.md, Notifications): the
//! fan-out finds what a rule is due for, claims it once and appends one note in the same
//! transaction; the conductor reads the notes after its cursor and decides who gets each.
//!
//! ```text
//! journal ─ fan-out (a rule × a new lead / overdue lead / payment / booking) ─ claim (rule, event) + note
//! GET /api/conductor/notifications?after ─ notes, texts opened
//! ```

use eyre::WrapErr;
use jiff::{SignedDuration, Timestamp, tz::TimeZone};
use panel_core::{
	booking::JOB_LATE_AFTER,
	funnel::CONTACT_SLA,
	ids::LeadId,
	invoice::InvoiceState,
	notify::{BookingChange, LeadNote, Note, Rendered},
};
use sa_alerts::{LEAD_STEPS, Localized, Rule, Tier};
use sa_wire::ids::BrandId;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
	Panel,
	seal::{note_aad, pii_aad},
	store::{
		self,
		notifications::{self as db, LeadCandidate, NewNote},
	},
};

/// A lead is told of as new while its creation is younger than this; older ones, when the
/// fan-out starts late, are left to the SLA reminder.
const NEW_LEAD_WINDOW: SignedDuration = SignedDuration::from_hours(1);

/// A lead is reminded of while it has been overdue for less than this.
const OVERDUE_WINDOW: SignedDuration = SignedDuration::from_hours(6);

const _: () = assert!(LEAD_STEPS[LEAD_STEPS.len() - 1].as_secs() == CONTACT_SLA.as_secs(), "the last step is the SLA");

/// A lead told of as new is told taken while that is younger than this.
const TAKEN_WINDOW: SignedDuration = SignedDuration::from_hours(24);

/// A payment is told of while its record is younger than this.
const PAYMENT_WINDOW: SignedDuration = SignedDuration::from_hours(24);

/// A booking made, moved or canceled is told of while its event is younger than this.
const BOOKING_WINDOW: SignedDuration = SignedDuration::from_hours(6);

/// A job is watched for lateness while its start is younger than this: an ETA is at most 10 h ahead.
const LATE_WINDOW: SignedDuration = SignedDuration::from_hours(12);

/// An invoice paid, cancelled or expired is told of while that is younger than this.
const INVOICE_WINDOW: SignedDuration = SignedDuration::from_hours(24);

/// A calendar that stays lost is told of again after this.
const CALENDAR_AGAIN: SignedDuration = SignedDuration::from_hours(24);

/// How long a note waits for the conductor.
const NOTE_KEEP: SignedDuration = SignedDuration::from_hours(24);

/// How long a claim is kept; every window above is shorter.
const CLAIM_KEEP: SignedDuration = SignedDuration::from_hours(24 * 7);

/// Candidates taken per rule per pass.
const BATCH: i64 = 50;

/// A note as the conductor reads it.
#[derive(Clone, Debug)]
pub struct Notification {
	pub seq: i64,
	pub rule: Rule,
	pub event_id: Uuid,
	pub created_at: Timestamp,
	pub text: Localized<Rendered>,
	/// The text with the customer's PII, when it carries any.
	pub text_pii: Option<Localized<Rendered>>,
	/// Who did what the note tells (typed the lead in, set the slot): they know of it already.
	pub skip_user: Option<Uuid>,
	/// A `contact_overdue`'s step of [`LEAD_STEPS`].
	pub step: Option<u8>,
	/// The earlier notes' events it makes moot.
	pub settles: Vec<Uuid>,
	/// A `job`'s worker: their sub.
	pub person: Option<Uuid>,
	/// The brand it is about.
	pub brand: Option<String>,
	/// The lead it is about, `(brand, lead)`.
	pub lead: Option<(String, String)>,
	/// The GMB whose landing that lead came to.
	pub gmb: Option<i64>,
	/// Its own, where it is not its rule's.
	pub tier: Option<Tier>,
	pub buttons: Vec<panel_core::notify::Button>,
}

#[derive(Deserialize, Serialize)]
struct SealedTexts {
	text: Localized<Plain>,
	text_pii: Option<Localized<Plain>>,
	tier: Option<Tier>,
}

#[derive(Deserialize, Serialize)]
struct Plain {
	text: String,
	code: Vec<[usize; 2]>,
}

impl From<&Rendered> for Plain {
	fn from(r: &Rendered) -> Self {
		Self {
			text: r.text.clone(),
			code: r.code.iter().map(|e| [e.offset, e.length]).collect(),
		}
	}
}

impl From<&Plain> for Rendered {
	fn from(p: &Plain) -> Self {
		Self {
			text: p.text.clone(),
			code: p.code.iter().map(|&[offset, length]| panel_core::notify::Entity { offset, length }).collect(),
		}
	}
}

/// What the fan-out claims before a note is appended.
enum Claim {
	/// An event, told once under the note's rule (and its event).
	Once(Uuid),
	/// A waiting lead's creation, up to a step of [`LEAD_STEPS`].
	Step(Uuid, u8),
	/// A lead's creation, told taken once.
	Taken(Uuid),
}

/// The event a waiting lead's step is told under.
fn step_event(creation: Uuid, step: u8) -> Uuid {
	crate::derived_id(b"sa-panel/contact-overdue/v1/", &[creation.as_bytes(), &[step]])
}

/// A slot as the place reads it: Paris time (every place is in France, v1), or UTC, said so,
/// where the system has no time zone database.
fn place_time(at: Timestamp) -> String {
	match jiff::tz::TimeZone::get("Europe/Paris") {
		Ok(tz) => at.to_zoned(tz).strftime("%Y-%m-%d %H:%M (Paris)").to_string(),
		Err(_) => at.strftime("%Y-%m-%d %H:%M UTC").to_string(),
	}
}

fn text_field(pii: &Value, field: &str) -> Option<String> {
	pii.get(field).and_then(Value::as_str).map(str::to_owned)
}

/// How soon the customer said they need it: the landings' extra `urgency`, where a form asked.
fn urgency(pii: &Value) -> Option<Tier> {
	match pii.get("urgency")?.as_str()? {
		"today" => Some(Tier::Urgent),
		"week" => Some(Tier::Important),
		"compare" | "later" => Some(Tier::Info),
		_ => None, // a landing's own answer: as a lead that said nothing
	}
}

impl Panel {
	/// Appends a note for what the rules say is due at `now`: new leads, overdue leads,
	/// payments and bookings, each once. Safe on several processes at once: each candidate is
	/// claimed with its note. Prunes notes past `NOTE_KEEP`. How many notes were appended.
	pub async fn fan_out(&self, now: Timestamp) -> eyre::Result<usize> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for the fan-out")?;
		db::prune(&mut conn, now - NOTE_KEEP, now - CLAIM_KEEP).await?;
		let new = db::new_leads(&mut conn, now - NEW_LEAD_WINDOW, BATCH).await?;
		let steps: Vec<Timestamp> = LEAD_STEPS.iter().map(|after| now - *after).collect();
		let waiting = db::waiting_leads(&mut conn, now - CONTACT_SLA - OVERDUE_WINDOW, &steps, BATCH).await?;
		let payments = db::new_payments(&mut conn, now - PAYMENT_WINDOW, BATCH).await?;
		let mut appended = 0;
		for c in &new {
			let note = |pii: bool| {
				let lead = self.lead_note(c, pii)?;
				Ok(match c.suspect {
					None => Note::NewLead(lead),
					Some(suspect) => Note::SuspectLead { lead, suspect },
				})
			};
			let lead = Some((c.brand_id.as_str(), Some(c.lead_id.as_str())));
			let tier = match c.suspect {
				Some(_) => Some(Tier::Info),
				None => self.lead_pii(c)?.as_ref().and_then(urgency),
			};
			appended += self.append(&mut conn, Claim::Once(c.event_id), lead, c.entered_by, note, tier, &[], None, now).await?;
		}
		for (c, step) in &waiting {
			let waiting = c.created_at.map_or(CONTACT_SLA, |at| now.duration_since(at));
			let note = |pii: bool| {
				Ok(Note::ContactOverdue {
					lead: self.lead_note(c, pii)?,
					waiting,
				})
			};
			let lead = Some((c.brand_id.as_str(), Some(c.lead_id.as_str())));
			appended += self.append(&mut conn, Claim::Step(c.event_id, *step), lead, None, note, None, &[], None, now).await?;
		}
		for (c, contacted, taker) in db::taken_leads(&mut conn, now - TAKEN_WINDOW, BATCH).await? {
			let waited = contacted.zip(c.created_at).map(|(to, from)| to.duration_since(from));
			let by = match taker {
				Some(t) => store::users::name_of(&mut conn, t).await?,
				None => None,
			};
			let note = |pii: bool| {
				Ok(Note::LeadTaken {
					lead: self.lead_note(&c, pii)?,
					waited,
					by: by.clone(),
				})
			};
			let lead = Some((c.brand_id.as_str(), Some(c.lead_id.as_str())));
			let settles: Vec<Uuid> = std::iter::once(c.event_id).chain((1..=LEAD_STEPS.len() as u8).map(|step| step_event(c.event_id, step))).collect();
			appended += self.append(&mut conn, Claim::Taken(c.event_id), lead, taker, note, None, &settles, None, now).await?;
		}
		for p in payments {
			let lead = Some((p.brand_id.as_str(), Some(p.lead_id.as_str())));
			let note = Note::PaymentReceived {
				brand: p.brand_id.clone(),
				lead: p.lead_id.clone(),
				billed: p.billed,
				commission: p.commission,
				currency: p.currency,
			};
			appended += self.append(&mut conn, Claim::Once(p.event_id), lead, None, |_| Ok(note.clone()), None, &[], None, now).await?;
		}
		for t in store::bookings::to_tell(&mut conn, now - BOOKING_WINDOW, BATCH).await? {
			let change = match (t.kind.as_str(), t.moved) {
				("created" | "assigned", true) => BookingChange::Moved,
				("created" | "set" | "assigned", _) => BookingChange::Booked,
				_ => BookingChange::Canceled,
			};
			let lead = match &t.lead_id {
				Some(l) => {
					let (brand, lead) = (BrandId::parse(&t.brand_id)?, LeadId::parse(l)?);
					store::reads::lead(&mut conn, &brand, &lead).await?
				}
				None => None,
			};
			let candidate = lead.map(|row| LeadCandidate {
				event_id: row.creation.as_ref().map_or(t.event_id, |c| c.event_id),
				pii: row.creation.and_then(|c| c.pii),
				brand_id: row.brand_id,
				lead_id: row.lead_id,
				location_id: row.location_id,
				created_at: row.created_at,
				entered_by: None,
				suspect: None,
			});
			let slot = t.start_at.map(place_time);
			let note = |pii: bool| {
				Ok(Note::Booking {
					change,
					brand: t.brand_id.clone(),
					lead: candidate.as_ref().map(|c| self.lead_note(c, pii)).transpose()?,
					slot: slot.clone(),
					provider: t.provider.clone().unwrap_or_else(|| "manual".to_owned()),
					worker: t.worker.clone(),
				})
			};
			let lead = candidate.as_ref().map(|c| (c.brand_id.as_str(), Some(c.lead_id.as_str())));
			appended += self.append(&mut conn, Claim::Once(t.event_id), lead, t.by, note, None, &[], None, now).await?;
		}
		for j in store::bookings::jobs_to_tell(&mut conn, now - BOOKING_WINDOW, BATCH).await? {
			let (brand, lead) = (BrandId::parse(&j.brand_id)?, LeadId::parse(&j.lead_id)?);
			let row = store::reads::lead(&mut conn, &brand, &lead)
				.await?
				.ok_or_else(|| eyre::eyre!("a job of lead {brand}/{lead}, which is not there"))?;
			let candidate = Self::candidate(row, j.event_id);
			let change = match (j.canceled, j.moved) {
				(true, _) => BookingChange::Canceled,
				(false, true) => BookingChange::Moved,
				(false, false) => BookingChange::Booked,
			};
			let slot = j.start_at.map(place_time);
			let given = |pii: bool| {
				Ok(Note::Job {
					change,
					lead: self.lead_note(&candidate, pii)?,
					slot: slot.clone(),
				})
			};
			let taken = |pii: bool| {
				Ok(Note::JobTaken {
					lead: self.lead_note(&candidate, pii)?,
					slot: slot.clone(),
				})
			};
			let lead = Some((candidate.brand_id.as_str(), Some(candidate.lead_id.as_str())));
			let mut tx = store::begin_write(&mut *conn).await?;
			if !db::claim_fanout(&mut tx, Rule::Job, j.event_id, now).await? {
				continue;
			}
			// one claim for every worker the event concerns
			if let Some(worker) = j.worker {
				self.write_note(&mut tx, j.event_id, None, lead, None, &given, None, &[], Some(worker), now).await?;
				appended += 1;
			}
			if let Some(from) = j.taken_from {
				let event = crate::derived_id(b"sa-panel/job-taken/v1/", &[j.event_id.as_bytes()]);
				self.write_note(&mut tx, event, None, lead, None, &taken, None, &[], Some(from), now).await?;
				appended += 1;
			}
			tx.commit().await.wrap_err("committing a job's notes")?;
		}
		for (brand, lead, worker) in store::bookings::booked_between(&mut conn, now - LATE_WINDOW, now - JOB_LATE_AFTER).await? {
			let (brand, lead) = (BrandId::parse(&brand)?, LeadId::parse(&lead)?);
			let row = store::reads::lead(&mut conn, &brand, &lead)
				.await?
				.ok_or_else(|| eyre::eyre!("a booked job of lead {brand}/{lead}, which is not there"))?;
			if !row.booking.late(now) {
				continue;
			}
			let due = row.booking.due().expect("a late job has a start");
			let slot = place_time(row.booking.start_at.expect("a late job has a start"));
			let eta = row.booking.progress.and_then(|p| p.eta_at).map(place_time);
			let event = crate::derived_id(
				b"sa-panel/job-late/v1/",
				&[brand.as_str().as_bytes(), lead.as_str().as_bytes(), &due.as_microsecond().to_be_bytes()],
			);
			let candidate = Self::candidate(row, event);
			let note = |pii: bool| {
				Ok(Note::JobLate {
					lead: self.lead_note(&candidate, pii)?,
					slot: slot.clone(),
					worker: worker.clone(),
					eta: eta.clone(),
				})
			};
			let lead = Some((candidate.brand_id.as_str(), Some(candidate.lead_id.as_str())));
			appended += self.append(&mut conn, Claim::Once(event), lead, None, note, None, &[], None, now).await?;
		}
		for (event, brand, lead, worker) in store::bookings::no_shows_to_tell(&mut conn, now - BOOKING_WINDOW, BATCH).await? {
			let (brand, lead) = (BrandId::parse(&brand)?, LeadId::parse(&lead)?);
			let row = store::reads::lead(&mut conn, &brand, &lead)
				.await?
				.ok_or_else(|| eyre::eyre!("a no-show of lead {brand}/{lead}, which is not there"))?;
			let slot = row.booking.start_at.map(place_time);
			let deposit = row.booking.deposit.as_ref().map(|d| (d.amount.minor, d.amount.currency.to_string()));
			let candidate = Self::candidate(row, event);
			let note = |pii: bool| {
				Ok(Note::NoShow {
					lead: self.lead_note(&candidate, pii)?,
					slot: slot.clone(),
					worker: worker.clone(),
					deposit: deposit.clone(),
				})
			};
			let lead = Some((candidate.brand_id.as_str(), Some(candidate.lead_id.as_str())));
			appended += self.append(&mut conn, Claim::Once(event), lead, None, note, None, &[], None, now).await?;
		}
		for r in db::refunds_to_tell(&mut conn, now - BOOKING_WINDOW, BATCH).await? {
			let (brand, lead) = (BrandId::parse(&r.brand_id)?, LeadId::parse(&r.lead_id)?);
			let row = store::reads::lead(&mut conn, &brand, &lead)
				.await?
				.ok_or_else(|| eyre::eyre!("deposit refunded for lead {brand}/{lead}, which is not there"))?;
			let slot = row.booking.start_at.map(place_time);
			let candidate = Self::candidate(row, r.event_id);
			let note = |pii: bool| {
				Ok(Note::DepositRefunded {
					lead: self.lead_note(&candidate, pii)?,
					slot: slot.clone(),
					amount: r.amount,
					currency: r.currency.clone(),
				})
			};
			let lead = Some((candidate.brand_id.as_str(), Some(candidate.lead_id.as_str())));
			appended += self.append(&mut conn, Claim::Once(r.event_id), lead, None, note, None, &[], None, now).await?;
		}
		for i in db::settled_invoices(&mut conn, now - INVOICE_WINDOW, BATCH).await? {
			let note = match i.state {
				InvoiceState::Paid => Note::InvoicePaid { amount: i.amount, memo: i.memo },
				state => Note::InvoiceLost {
					amount: i.amount,
					memo: i.memo,
					expired: state == InvoiceState::Expired,
				},
			};
			appended += self.append(&mut conn, Claim::Once(i.id), None, None, |_| Ok(note.clone()), None, &[], None, now).await?;
		}
		Ok(appended)
	}

	/// `brand`'s Google Calendar has failed to be read for a while, with `why`: told at most
	/// once in `CALENDAR_AGAIN`, under an event named by the brand and the UTC day.
	pub async fn alerts_calendar_lost(&self, brand: &BrandId, why: &str, now: Timestamp) -> eyre::Result<()> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for a calendar lost")?;
		let of = |days_ago: i64| {
			let day = (now - SignedDuration::from_hours(24 * days_ago)).to_zoned(TimeZone::UTC).date().to_string();
			crate::derived_id(
				b"sa-panel/calendar-lost/v1/",
				&[Rule::CalendarLost.as_ref().as_bytes(), brand.as_str().as_bytes(), day.as_bytes()],
			)
		};
		for days_ago in [0, 1] {
			if db::told_since(&mut conn, Rule::CalendarLost, of(days_ago), now - CALENDAR_AGAIN).await? {
				return Ok(());
			}
		}
		let note = Note::CalendarLost {
			brand: brand.as_str().to_owned(),
			error: why.to_owned(),
		};
		self.append(&mut conn, Claim::Once(of(0)), Some((brand.as_str(), None)), None, |_| Ok(note.clone()), None, &[], None, now)
			.await?;
		Ok(())
	}

	/// One candidate: claimed, and its note appended, in one transaction, so a claim never
	/// stands without its note. `note(true)` is the note with the customer's PII.
	#[expect(clippy::too_many_arguments, reason = "the candidate and the pass's context, each named at the call site")]
	async fn append(
		&self,
		conn: &mut sqlx::SqliteConnection,
		claim: Claim,
		lead: Option<(&str, Option<&str>)>,
		skip_user: Option<Uuid>,
		note: impl Fn(bool) -> eyre::Result<Note> + Sync,
		tier: Option<Tier>,
		settles: &[Uuid],
		person: Option<Uuid>,
		now: Timestamp,
	) -> eyre::Result<usize> {
		let rule = note(false)?.rule();
		let mut tx = store::begin_write(&mut *conn).await?;
		let (claimed, event, step) = match claim {
			Claim::Once(event) => (db::claim_fanout(&mut tx, rule, event, now).await?, event, None),
			Claim::Step(creation, step) => (db::claim_step(&mut tx, creation, step, now).await?, step_event(creation, step), Some(step)),
			Claim::Taken(creation) => (
				db::claim_fanout(&mut tx, rule, creation, now).await?,
				crate::derived_id(b"sa-panel/lead-taken/v1/", &[creation.as_bytes()]),
				None,
			),
		};
		assert_eq!(step.is_some(), rule == Rule::ContactOverdue, "a step is a waiting lead's");
		if !claimed {
			return Ok(0);
		}
		self.write_note(&mut tx, event, step, lead, skip_user, &note, tier, settles, person, now).await?;
		tx.commit().await.wrap_err("committing a note")?;
		Ok(1)
	}

	/// One note, in the transaction that claimed what it tells.
	#[expect(clippy::too_many_arguments, reason = "the note and the pass's context, each named at the call site")]
	async fn write_note(
		&self,
		tx: &mut sqlx::SqliteConnection,
		event: Uuid,
		step: Option<u8>,
		lead: Option<(&str, Option<&str>)>,
		skip_user: Option<Uuid>,
		note: &(dyn Fn(bool) -> eyre::Result<Note> + Sync),
		tier: Option<Tier>,
		settles: &[Uuid],
		person: Option<Uuid>,
		now: Timestamp,
	) -> eyre::Result<()> {
		let without = note(false)?;
		let rule = without.rule();
		assert_eq!(person.is_some(), rule == Rule::Job, "a job is its worker's");
		let with = note(true)?;
		let (text, pii) = (Localized::of(|locale| without.render(locale)), Localized::of(|locale| with.render(locale)));
		let texts = SealedTexts {
			text: Localized::of(|locale| Plain::from(&text[locale])),
			text_pii: (pii != text).then(|| Localized::of(|locale| Plain::from(&pii[locale]))),
			tier,
		};
		let plain = Zeroizing::new(serde_json::to_vec(&texts).wrap_err("serializing a note")?);
		let sealed = self.key.seal(&note_aad(rule.as_ref(), event), &plain)?;
		db::append(
			tx,
			&NewNote {
				rule,
				event_id: event,
				brand: lead.map(|(b, _)| b),
				lead: lead.and_then(|(_, l)| l),
				buttons: without.buttons().iter().map(|b| b.as_str()).collect(),
				step,
				settles,
				person,
				skip_user,
				texts_sealed: &sealed,
				data_key_fp: self.key.fingerprint(),
			},
			now,
		)
		.await?;
		tracing::info!(%rule, %event, "notification: appended");
		Ok(())
	}

	/// The notes after `after`, oldest first, at most `limit`, their texts opened.
	pub async fn notifications(&self, after: i64, limit: i64) -> eyre::Result<Vec<Notification>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for the notes")?;
		db::after(&mut conn, after, limit)
			.await?
			.into_iter()
			.map(|n| {
				eyre::ensure!(n.data_key_fp.as_slice() == self.key.fingerprint(), "note {} was sealed under another PANEL_DATA_KEY", n.seq);
				let plain = self
					.key
					.open(&note_aad(&n.rule, n.event_id), &n.texts_sealed)
					.wrap_err_with(|| format!("opening note {}", n.seq))?;
				let texts: SealedTexts = serde_json::from_slice(&plain).wrap_err("a stored note is not one")?;
				let buttons = n
					.buttons
					.iter()
					.map(|b| panel_core::notify::Button::from_name(b).ok_or_else(|| eyre::eyre!("note {} names no button {b:?}", n.seq)))
					.collect::<eyre::Result<_>>()?;
				Ok(Notification {
					seq: n.seq,
					rule: n.rule.parse().wrap_err_with(|| format!("note {} has an unknown rule", n.seq))?,
					event_id: n.event_id,
					created_at: n.created_at,
					text: Localized::of(|locale| Rendered::from(&texts.text[locale])),
					text_pii: texts.text_pii.map(|pii| Localized::of(|locale| Rendered::from(&pii[locale]))),
					skip_user: n.skip_user,
					step: n.step,
					settles: n.settles,
					person: n.person,
					brand: n.brand,
					lead: n.lead,
					gmb: n.gmb,
					tier: texts.tier,
					buttons,
				})
			})
			.collect()
	}

	/// When each source key last had an event received.
	pub async fn received_by_key(&self) -> eyre::Result<Vec<(String, Timestamp)>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for the receipts")?;
		db::received_by_key(&mut conn).await
	}

	/// A lead as its notes show it; `event` stands for its creation when none is journaled.
	fn candidate(row: store::reads::LeadRow, event: Uuid) -> LeadCandidate {
		LeadCandidate {
			event_id: row.creation.as_ref().map_or(event, |c| c.event_id),
			pii: row.creation.and_then(|c| c.pii),
			brand_id: row.brand_id,
			lead_id: row.lead_id,
			location_id: row.location_id,
			created_at: row.created_at,
			entered_by: None,
			suspect: None,
		}
	}

	/// A lead as a note shows it: with `pii`, what the customer left at its creation.
	fn lead_note(&self, c: &LeadCandidate, pii: bool) -> eyre::Result<LeadNote> {
		let mut note = LeadNote {
			brand: c.brand_id.clone(),
			location: c.location_id.clone(),
			..LeadNote::default()
		};
		if !pii {
			return Ok(note);
		}
		if let Some(pii) = self.lead_pii(c)? {
			note.name = text_field(&pii, "name");
			note.need = text_field(&pii, "need");
			note.phone = text_field(&pii, "phone");
		}
		Ok(note)
	}

	/// What the customer left at a lead's creation.
	fn lead_pii(&self, c: &LeadCandidate) -> eyre::Result<Option<Value>> {
		let Some((blob, fp)) = &c.pii else { return Ok(None) };
		eyre::ensure!(fp.as_slice() == self.key.fingerprint(), "the PII of event {} was sealed under another PANEL_DATA_KEY", c.event_id);
		let plain = self.key.open(&pii_aad(c.event_id), blob).wrap_err_with(|| format!("opening the PII of event {}", c.event_id))?;
		Ok(Some(serde_json::from_slice(&plain).wrap_err("stored PII is not JSON")?))
	}
}
