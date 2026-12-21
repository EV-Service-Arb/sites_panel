//! A job as its worker reports it, and the operator's calls on it (docs/ARCHITECTURE.md, Jobs).
//!
//! ```text
//! worker ─ on the way {eta} · on site · called ─▶ booking.progressed · booking.called
//! worker ─ photo {role} ─▶ JPEG, APPn/COM dropped, sealed ─▶ PhotoStore ─▶ booking.photo_added
//! worker ─ done (a work photo) · no show (on site, a door photo) {note} ─▶ booking.status_changed, the note in its PII
//! worker ─ paid {amount, method} ─▶ payment.received, the commission at their calendar's commission_bp
//! operator ─ no show: close ─▶ booking.no_show_decided{close}
//! operator ─ no show: refund ─▶ the provider refunds ─▶ booking.no_show_decided{refund}, booking.refunded
//! operator ─ hold {until} ─▶ booking.hold_extended
//! purge pass ─ past PHOTO_RETENTION, or never journaled ─▶ the object deleted, the row purged
//! ```

use std::{
	collections::BTreeMap,
	path::{Path, PathBuf},
};

use eyre::WrapErr;
use jiff::{SignedDuration, Timestamp};
use panel_core::{
	booking::{BookingStatus, Closed, JOB_LIMITS, NoShowDecision, OperatorAction, PhotoRole, Step},
	fact::PaymentMethod,
	ids::{EventId, LeadId},
};
use sa_wire::ids::BrandId;
use serde_json::json;
use uuid::Uuid;

use crate::{
	Outcome, Panel,
	calendar::Appointment,
	deposit::Refunder,
	operator::{ActionError, Actor, Conflict, Done, Payment, Pii, idempotent_id, new_uuid, own_event, subject_of},
	seal::photo_aad,
	store::{
		calendars::{self, StoredWorker},
		events,
		jobs::{self, StoredPayment, StoredPhoto},
		reads::{self, LeadRow},
	},
};

pub const PHOTO_RETENTION: SignedDuration = SignedDuration::from_hours(24 * 120);
/// An upload whose event never came: its request failed between the two.
const ORPHAN_AFTER: SignedDuration = SignedDuration::from_hours(1);
/// A checkout session expires at most a day after it is made, and it outlives its hold.
const HOLD_MAX_AHEAD: SignedDuration = SignedDuration::from_hours(23);

/// Where a photo's sealed bytes are kept, by its key.
pub trait PhotoStore {
	fn put(&self, key: &str, sealed: Vec<u8>) -> impl Future<Output = eyre::Result<()>> + Send;
	/// `None`: no such object.
	fn get(&self, key: &str) -> impl Future<Output = eyre::Result<Option<Vec<u8>>>> + Send;
	/// Done also when it is gone already.
	fn delete(&self, key: &str) -> impl Future<Output = eyre::Result<()>> + Send;
}

/// Photos as files of one directory.
#[derive(Clone, Debug)]
pub struct LocalPhotos {
	dir: PathBuf,
}
impl LocalPhotos {
	pub fn try_new(dir: &Path) -> eyre::Result<Self> {
		std::fs::create_dir_all(dir).wrap_err_with(|| format!("creating the photo directory {}", dir.display()))?;
		Ok(Self { dir: dir.to_owned() })
	}

	fn path(&self, key: &str) -> eyre::Result<PathBuf> {
		eyre::ensure!(Uuid::try_parse(key).is_ok(), "photo key {key:?} is no photo id");
		Ok(self.dir.join(key))
	}
}
impl PhotoStore for LocalPhotos {
	async fn put(&self, key: &str, sealed: Vec<u8>) -> eyre::Result<()> {
		tokio::fs::write(self.path(key)?, sealed).await.wrap_err_with(|| format!("writing photo {key}"))
	}

	async fn get(&self, key: &str) -> eyre::Result<Option<Vec<u8>>> {
		match tokio::fs::read(self.path(key)?).await {
			Ok(b) => Ok(Some(b)),
			Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
			Err(e) => Err(e).wrap_err_with(|| format!("reading photo {key}")),
		}
	}

	async fn delete(&self, key: &str) -> eyre::Result<()> {
		match tokio::fs::remove_file(self.path(key)?).await {
			Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e).wrap_err_with(|| format!("deleting photo {key}")),
			_ => Ok(()),
		}
	}
}

/// Why a photo is not answered.
#[derive(Debug, thiserror::Error)]
pub enum PhotoError {
	#[error("not found")]
	NotFound,
	/// Purged after [`PHOTO_RETENTION`].
	#[error("the photo is gone")]
	Gone,
	#[error(transparent)]
	Internal(#[from] eyre::Report),
}

/// A worker's own appointments, as their screen reads them.
#[derive(Clone, Debug)]
pub struct Jobs {
	/// Who the caller is; `None`: no worker yet.
	pub worker: Option<StoredWorker>,
	pub jobs: Vec<Job>,
}

#[derive(Clone, Debug)]
pub struct Job {
	pub appointment: Appointment,
	/// Its calendar's time zone; `None`: its place left every calendar since.
	pub time_zone: Option<String>,
	/// The worker's share there, in basis points; `None`: not agreed.
	pub commission_bp: Option<u32>,
	/// Its brand as the customer knows it; `None`: no landing of it has declared it.
	pub brand_name: Option<String>,
	pub photos: Vec<StoredPhoto>,
	pub payments: Vec<StoredPayment>,
}

/// A JPEG without its APP1–APP15 and COM segments (EXIF and its GPS, XMP, comments); `None`
/// for anything but a whole baseline or progressive JPEG.
fn stripped(jpeg: &[u8]) -> Option<Vec<u8>> {
	let rest = jpeg.strip_prefix(&[0xff, 0xd8])?;
	if !jpeg.ends_with(&[0xff, 0xd9]) {
		return None;
	}
	let mut out = vec![0xff, 0xd8];
	let mut at = 0;
	//LOOP: `at` grows by at least 4 each segment, and a read past the end returns
	loop {
		let (&[0xff, marker], tail) = rest.get(at..)?.split_first_chunk::<2>()? else { return None };
		let len = usize::from(u16::from_be_bytes(*tail.first_chunk::<2>()?));
		let segment = rest.get(at..at + 2 + len)?;
		if len < 2 {
			return None;
		}
		if !(matches!(marker, 0xe1..=0xef | 0xfe)) {
			out.extend_from_slice(segment);
		}
		at += 2 + len;
		if marker == 0xda {
			out.extend_from_slice(rest.get(at..)?);
			return Some(out);
		}
	}
}

/// After every event of the lead, as an operator's are.
fn after(current: &LeadRow, now: Timestamp) -> Timestamp {
	now.max(current.last_event_at + SignedDuration::from_micros(1))
}

impl Panel {
	/// The lead, if its slot is given to the worker `sub` signed in as; else not found.
	async fn their_job(&self, sub: Uuid, brand: &BrandId, lead: &LeadId) -> Result<(LeadRow, i64), ActionError> {
		let current = self.lead_row(brand, lead).await?.ok_or(ActionError::NotFound)?;
		let Some(worker) = current.booking.worker else { return Err(ActionError::NotFound) };
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection")?;
		if calendars::worker_sub(&mut conn, worker).await? != Some(sub) {
			return Err(ActionError::NotFound);
		}
		Ok((current, worker))
	}

	/// The worker `sub` signed in as, and the appointments given to them, with their customers'
	/// contact, photos and payments.
	pub async fn jobs(&self, sub: Uuid, from: Timestamp, to: Timestamp) -> eyre::Result<Jobs> {
		let (worker, rows) = {
			let mut conn = self.store.pool().acquire().await.wrap_err("a connection")?;
			(calendars::worker_by_sub(&mut conn, sub).await?, reads::jobs(&mut conn, sub, from, to).await?)
		};
		let appointed = self.appointed(rows, Pii::Reveal).await?;
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection")?;
		let mut jobs = Vec::with_capacity(appointed.len());
		let mut names: BTreeMap<String, Option<String>> = BTreeMap::new();
		for a in appointed {
			let brand = BrandId::parse(&a.lead.brand_id)?;
			let calendar = match &a.lead.location_id {
				Some(slug) => calendars::of_place(&mut conn, &brand, slug).await?,
				None => None,
			};
			let commission_bp = match (&calendar, &worker) {
				(Some(c), Some(w)) => calendars::members(&mut conn, c.id).await?.into_iter().find(|m| m.worker == w.id).and_then(|m| m.commission_bp),
				_ => None,
			};
			let brand_name = match names.get(&a.lead.brand_id) {
				Some(n) => n.clone(),
				None => {
					let n = events::brand_name(&mut conn, &a.lead.brand_id).await?;
					names.insert(a.lead.brand_id.clone(), n.clone());
					n
				}
			};
			jobs.push(Job {
				brand_name,
				photos: jobs::photos(&mut conn, &a.lead.brand_id, &a.lead.lead_id).await?,
				payments: jobs::payments(&mut conn, &a.lead.brand_id, &a.lead.lead_id).await?,
				time_zone: calendar.map(|c| c.time_zone),
				commission_bp,
				appointment: a,
			});
		}
		Ok(Jobs { worker, jobs })
	}

	/// A worker on the way, there in `eta_minutes`, or on site.
	#[expect(clippy::too_many_arguments, reason = "the job, the step and its ETA, each named at the call site")]
	pub async fn progress_job(&self, by: Actor, sub: Uuid, brand: &BrandId, lead: &LeadId, step: Step, eta_minutes: Option<u32>, now: Timestamp) -> Result<EventId, ActionError> {
		let (current, _) = self.their_job(sub, brand, lead).await?;
		if current.booking.status != BookingStatus::Booked {
			return Err(Conflict::NotBooked.into());
		}
		if current.booking.progress.is_some_and(|p| p.step == Step::OnSite) {
			return Err(Conflict::Arrived.into());
		}
		let at = after(&current, now);
		let mut properties = json!({"step": step.as_str()});
		match (step, eta_minutes) {
			(Step::OnTheWay, Some(m)) if (1..=JOB_LIMITS.eta_max_minutes).contains(&m) => properties["etaAt"] = json!((at + SignedDuration::from_mins(m.into())).to_string()),
			(Step::OnSite, None) => {}
			_ =>
				return Err(ActionError::Invalid(panel_core::Invalid::new(format!(
					"eta_minutes: 1 to {} on the way, and only there",
					JOB_LIMITS.eta_max_minutes
				)))),
		}
		Ok(self.act(by, None, "booking.progressed", subject_of(&current), properties, None, at).await?.value.1)
	}

	/// A worker called the customer of their job.
	pub async fn called_job(&self, by: Actor, sub: Uuid, brand: &BrandId, lead: &LeadId, now: Timestamp) -> Result<EventId, ActionError> {
		let (current, _) = self.their_job(sub, brand, lead).await?;
		if current.booking.status != BookingStatus::Booked {
			return Err(Conflict::NotBooked.into());
		}
		Ok(self.act(by, None, "booking.called", subject_of(&current), json!({}), None, after(&current, now)).await?.value.1)
	}

	/// A photo of a worker's booked job, stored sealed without its metadata; its id.
	#[expect(clippy::too_many_arguments, reason = "the job, the photo and its role, each named at the call site")]
	pub async fn add_photo(&self, store: &impl PhotoStore, by: Actor, sub: Uuid, brand: &BrandId, lead: &LeadId, role: PhotoRole, jpeg: &[u8], now: Timestamp) -> Result<Uuid, ActionError> {
		let invalid = |why: String| ActionError::Invalid(panel_core::Invalid::new(why));
		if jpeg.len() > JOB_LIMITS.photo_max_bytes {
			return Err(invalid(format!("photo: at most {} bytes", JOB_LIMITS.photo_max_bytes)));
		}
		let plain = stripped(jpeg).ok_or_else(|| invalid("photo: must be a JPEG".into()))?;
		let (current, worker) = self.their_job(sub, brand, lead).await?;
		if current.booking.status != BookingStatus::Booked {
			return Err(Conflict::NotBooked.into());
		}
		let id = new_uuid(now);
		let key = id.to_string();
		let sealed = self.key.seal(&photo_aad(id), &plain).wrap_err("sealing a photo")?;
		let mut tx = self.store.begin_write().await?;
		if jobs::count(&mut tx, brand.as_str(), lead.as_str()).await? >= JOB_LIMITS.photos_per_job {
			return Err(Conflict::PhotoLimit.into());
		}
		jobs::insert_photo(&mut tx, id, brand.as_str(), lead.as_str(), worker, role, &key, sealed.len(), &self.key.fingerprint(), now).await?;
		tx.commit().await.wrap_err("committing a photo's upload")?;
		store.put(&key, sealed).await?;
		let properties = json!({"photoId": id.to_string(), "role": role.as_str()});
		self.act(by, None, "booking.photo_added", subject_of(&current), properties, None, after(&current, now)).await?;
		Ok(id)
	}

	/// A photo of a lead, opened: for its worker `worker` (anyone else's is not found), or for
	/// an operator with `None`, who may see the lead.
	pub async fn photo(&self, store: &impl PhotoStore, brand: &BrandId, lead: &LeadId, id: Uuid, worker: Option<Uuid>) -> Result<Vec<u8>, PhotoError> {
		if let Some(sub) = worker {
			match self.their_job(sub, brand, lead).await {
				Ok(_) => {}
				Err(ActionError::Internal(e)) => return Err(e.into()),
				Err(_) => return Err(PhotoError::NotFound),
			}
		}
		let photo = {
			let mut conn = self.store.pool().acquire().await.wrap_err("a connection")?;
			jobs::photo(&mut conn, brand.as_str(), lead.as_str(), id).await?.ok_or(PhotoError::NotFound)?
		};
		if photo.purged_at.is_some() {
			return Err(PhotoError::Gone);
		}
		if photo.data_key_fp != self.key.fingerprint() {
			return Err(eyre::eyre!("photo {id} was sealed under another PANEL_DATA_KEY").into());
		}
		let sealed = store.get(&photo.object_key).await?.ok_or_else(|| eyre::eyre!("photo {id} is kept, its object is not"))?;
		Ok(self.key.open(&photo_aad(id), &sealed).wrap_err_with(|| format!("opening photo {id}"))?.to_vec())
	}

	/// A worker closes a slot given to them: done, showing the work, or no show, from the door.
	/// `note` goes in the event's PII.
	#[expect(clippy::too_many_arguments, reason = "the job, how it closed and the note, each named at the call site")]
	pub async fn close_job(&self, by: Actor, sub: Uuid, brand: &BrandId, lead: &LeadId, closed: Closed, note: Option<String>, now: Timestamp) -> Result<EventId, ActionError> {
		let (current, _) = self.their_job(sub, brand, lead).await?;
		if !current.booking.status.allows(OperatorAction::Close(closed)) {
			return Err(Conflict::NotBooked.into());
		}
		let photos = {
			let mut conn = self.store.pool().acquire().await.wrap_err("a connection")?;
			jobs::photos(&mut conn, brand.as_str(), lead.as_str()).await?
		};
		let shown = |role: PhotoRole| photos.iter().any(|p| p.role == role);
		match closed {
			Closed::Done if !shown(PhotoRole::Work) => return Err(Conflict::PhotoRequired.into()),
			Closed::NoShow if current.booking.progress.is_none_or(|p| p.step != Step::OnSite) => return Err(Conflict::NotArrived.into()),
			Closed::NoShow if !shown(PhotoRole::Door) => return Err(Conflict::PhotoRequired.into()),
			_ => {}
		}
		let note = note.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty());
		if note.as_ref().is_some_and(|n| n.chars().count() > JOB_LIMITS.note_max_chars) {
			return Err(ActionError::Invalid(panel_core::Invalid::new(format!("note: at most {} characters", JOB_LIMITS.note_max_chars))));
		}
		let properties = json!({ "status": closed.as_str() });
		let pii = note.map(|n| json!({"note": n}));
		Ok(self
			.act(by, None, "booking.status_changed", subject_of(&current), properties, pii, after(&current, now))
			.await?
			.value
			.1)
	}

	/// What a worker collected for their done job, our commission at their share.
	#[expect(clippy::too_many_arguments, reason = "the job and the payment's fields, each named at the call site")]
	pub async fn job_payment(
		&self,
		by: Actor,
		sub: Uuid,
		brand: &BrandId,
		lead: &LeadId,
		billed: i64,
		currency: &str,
		method: PaymentMethod,
		now: Timestamp,
	) -> Result<EventId, ActionError> {
		let invalid = |why: &str| ActionError::Invalid(panel_core::Invalid::new(why));
		if method == PaymentMethod::Stripe {
			return Err(invalid("method: cash or card"));
		}
		let (current, worker) = self.their_job(sub, brand, lead).await?;
		if current.booking.status != BookingStatus::Done {
			return Err(Conflict::NotDone.into());
		}
		let calendar = {
			let mut conn = self.store.pool().acquire().await.wrap_err("a connection")?;
			match &current.location_id {
				Some(slug) => match calendars::of_place(&mut conn, brand, slug).await? {
					Some(c) => Some(calendars::members(&mut conn, c.id).await?),
					None => None,
				},
				None => None,
			}
		};
		let members = calendar.ok_or(Conflict::NoCalendar)?;
		let bp = members.iter().find(|m| m.worker == worker).and_then(|m| m.commission_bp).ok_or(Conflict::CommissionUnsaid)?;
		let commission = billed.checked_mul(i64::from(bp)).ok_or_else(|| invalid("amount: too large"))? / 10_000;
		let p = Payment {
			billed,
			commission,
			currency: currency.to_owned(),
			method: Some(method),
		};
		Ok(self.record_payment_once(by, brand, lead, p, after(&current, now), None).await?.value)
	}

	/// The lead, a no-show not decided yet.
	async fn undecided(&self, brand: &BrandId, lead: &LeadId) -> Result<LeadRow, ActionError> {
		let current = self.lead_row(brand, lead).await?.ok_or(ActionError::NotFound)?;
		if current.booking.status != BookingStatus::NoShow {
			return Err(Conflict::NotNoShow.into());
		}
		if current.booking.no_show_decision.is_some() {
			return Err(Conflict::AlreadyDecided.into());
		}
		Ok(current)
	}

	/// An operator closes a no-show, its deposit kept; at most once per idempotency `key`.
	pub async fn close_no_show_once(&self, by: Actor, brand: &BrandId, lead: &LeadId, key: &str, now: Timestamp) -> Result<Done<EventId>, ActionError> {
		let id = idempotent_id(by, &format!("no-show/{brand}/{lead}"), key);
		if let Some(done) = self.replayed(by, Some(id)).await? {
			return Ok(done.map(|(_, e)| e));
		}
		let current = self.undecided(brand, lead).await?;
		let properties = json!({"decision": NoShowDecision::Close.as_str()});
		Ok(self
			.act(by, Some(id), "booking.no_show_decided", subject_of(&current), properties, None, after(&current, now))
			.await?
			.map(|(_, e)| e))
	}

	/// An operator refunds a no-show's deposit; at most once per idempotency `key`. The provider
	/// is asked first, under a key of the decision's: a decision journaled is a refund made.
	pub async fn refund_no_show_once(&self, refunder: &impl Refunder, by: Actor, brand: &BrandId, lead: &LeadId, key: &str, now: Timestamp) -> Result<Done<EventId>, ActionError> {
		let id = idempotent_id(by, &format!("no-show/{brand}/{lead}"), key);
		if let Some(done) = self.replayed(by, Some(id)).await? {
			return Ok(done.map(|(_, e)| e));
		}
		let current = self.undecided(brand, lead).await?;
		let deposit = current.booking.deposit.clone().ok_or(Conflict::NoDeposit)?;
		let refund_id = crate::derived_id(b"sa-panel/no-show-refunded/v1/", &[id.as_bytes()]);
		refunder.refund(&deposit.external_ref, refund_id).await?;
		let mut tx = self.store.begin_write().await?;
		let current = reads::lead(&mut tx, brand, lead).await?.ok_or(ActionError::NotFound)?;
		if current.booking.no_show_decision.is_some() || current.booking.deposit.as_ref() != Some(&deposit) {
			drop(tx);
			return match self.replayed(by, Some(id)).await? {
				Some(done) => Ok(done.map(|(_, e)| e)),
				None => Err(Conflict::AlreadyDecided.into()),
			};
		}
		let at = after(&current, now);
		let decided = own_event(
			by,
			id,
			"booking.no_show_decided",
			subject_of(&current),
			json!({"decision": NoShowDecision::Refund.as_str()}),
			None,
			at,
		);
		let mut refunded = own_event(
			by,
			refund_id,
			"booking.refunded",
			subject_of(&current),
			json!({"externalRef": deposit.external_ref, "amountCents": deposit.amount.minor, "currency": deposit.amount.currency.as_str()}),
			None,
			at + SignedDuration::from_micros(1),
		);
		refunded["source"] = json!({"kind": "booking", "id": "stripe"});
		for raw in [decided, refunded] {
			match self.write_own_in(&mut tx, raw, now).await? {
				Ok((Outcome::Accepted { .. }, _)) => {}
				Ok((other, _)) => return Err(eyre::eyre!("a no-show's refund for {brand}/{lead} not journaled: {other:?}").into()),
				Err(e) => return Err(ActionError::Invalid(e)),
			}
		}
		tx.commit().await.wrap_err("committing a no-show's refund")?;
		tracing::info!(user_id = %by.0, %brand, %lead, "no-show refunded");
		Ok(Done {
			value: EventId::from_raw(id),
			replayed: false,
		})
	}

	/// An operator holds a slot longer for its deposit: past its hold now, before its start.
	pub async fn extend_hold(&self, by: Actor, brand: &BrandId, lead: &LeadId, until: Timestamp, now: Timestamp) -> Result<EventId, ActionError> {
		let current = self.lead_row(brand, lead).await?.ok_or(ActionError::NotFound)?;
		let b = &current.booking;
		let (BookingStatus::Held, Some(hold), Some(start)) = (b.status, b.hold_until, b.start_at) else {
			return Err(Conflict::NotHeld.into());
		};
		if hold <= now {
			return Err(Conflict::NotHeld.into());
		}
		let invalid = |why: &str| ActionError::Invalid(panel_core::Invalid::new(why));
		if until <= hold {
			return Err(invalid("hold_until: after the hold now"));
		}
		if until >= start {
			return Err(invalid("hold_until: before the slot's start"));
		}
		if until > now + HOLD_MAX_AHEAD {
			return Err(invalid("hold_until: at most 23 hours ahead"));
		}
		let properties = json!({"holdUntil": until.to_string()});
		Ok(self
			.act(by, None, "booking.hold_extended", subject_of(&current), properties, None, after(&current, now))
			.await?
			.value
			.1)
	}

	/// Deletes the photos past [`PHOTO_RETENTION`], and the uploads never journaled; how many.
	pub async fn purge_photos(&self, store: &impl PhotoStore, now: Timestamp) -> eyre::Result<usize> {
		const BATCH: i64 = 100;
		let mut purged = 0;
		loop {
			let due = {
				let mut conn = self.store.pool().acquire().await.wrap_err("a connection")?;
				jobs::due(&mut conn, now - PHOTO_RETENTION, now - ORPHAN_AFTER, BATCH).await?
			};
			for (photo, journaled) in &due {
				store.delete(&photo.object_key).await?;
				let mut conn = self.store.pool().acquire().await.wrap_err("a connection")?;
				if *journaled {
					jobs::mark_purged(&mut conn, photo.id, now).await?;
					purged += 1;
				} else {
					jobs::delete_orphan(&mut conn, photo.id).await?;
				}
			}
			if due.len() < usize::try_from(BATCH)? {
				return Ok(purged);
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::stripped;

	#[test]
	fn a_jpeg_loses_its_metadata_and_keeps_its_image() {
		let jpeg = [
			&[0xff, 0xd8][..],
			&[0xff, 0xe0, 0x00, 0x04, 0x4a, 0x46],
			&[0xff, 0xe1, 0x00, 0x06, b'E', b'x', b'i', b'f'],
			&[0xff, 0xfe, 0x00, 0x03, b'c'],
			&[0xff, 0xda, 0x00, 0x02, 0x11, 0xff, 0x00, 0x22],
			&[0xff, 0xd9],
		]
		.concat();
		let want = [
			&[0xff, 0xd8][..],
			&[0xff, 0xe0, 0x00, 0x04, 0x4a, 0x46],
			&[0xff, 0xda, 0x00, 0x02, 0x11, 0xff, 0x00, 0x22],
			&[0xff, 0xd9],
		]
		.concat();
		assert_eq!(stripped(&jpeg), Some(want));
		assert_eq!(stripped(b"GIF89a"), None);
		assert_eq!(stripped(&[0xff, 0xd8, 0xff, 0xe1, 0x00, 0x40, 0xff, 0xd9]), None, "a segment past the end");
	}
}
