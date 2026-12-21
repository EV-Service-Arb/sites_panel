//! A held slot's deposit (docs/ARCHITECTURE.md, Calendars): the token a visitor pays and comes
//! back by, what the pay and paid pages read, and a payment journaled with what became of its
//! slot. The payment provider's calls are the server's; what to ask of it is decided here.
//!
//! ```text
//! held, the hold running ─────────────────────────────▶ booking.paid → booked
//! the hold lapsed (canceled by it, or about to be),
//!   its worker still free then, the slot ahead ───────▶ (booking.assigned, kind booking) booking.paid → booked
//! anything else ──────────────────────────────────────▶ (the lapse) booking.paid, booking.refunded → the provider refunds
//! ```
//!
//! Every event's id is derived from the provider's event, so a redelivery lands on what the
//! first delivery journaled, and a refund journaled whose call failed is asked for again.

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use eyre::WrapErr;
use hmac::Mac;
use jiff::{SignedDuration, Timestamp, tz::TimeZone};
use panel_contracts::SCHEMA;
use panel_core::{
	booking::{BookingStatus, Provider},
	calendar::{LIMITS, Prepay},
	ids::{LeadId, LocationId},
};
use sa_auth::SourceKind;
use sa_wire::ids::BrandId;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
	Outcome, Panel,
	calendar::{active, grid, lapse},
	operator::subject_of,
	store::{calendars, events, places, reads},
};

/// The bytes of a token's MAC kept: 128 bits.
const TAG: usize = 16;

/// The payment provider, refunding a deposit: once per `key` however often it is asked.
pub trait Refunder {
	fn refund(&self, payment_intent: &str, key: Uuid) -> impl Future<Output = eyre::Result<()>> + Send;
}

/// A slot waiting for its deposit.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Held {
	pub prepay: Prepay,
	pub hold_until: Timestamp,
}

/// A deposit the payment provider says was paid.
#[derive(Clone, Debug)]
pub struct Payment {
	/// The provider's event: one payment however often it is delivered.
	pub event: String,
	pub brand: BrandId,
	pub lead: LeadId,
	/// What the provider refunds it by.
	pub external_ref: String,
	pub amount_cents: i64,
	pub currency: String,
}

/// What a payment came to.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Settled {
	Booked,
	/// Journaled as refunded: the provider is to refund it, under this key.
	Refund {
		key: Uuid,
	},
	/// Delivered before, and nothing is left to ask of the provider.
	Duplicate,
}

/// A lead's slot as the paid page shows it.
#[derive(Clone, Debug)]
pub struct Page {
	pub status: BookingStatus,
	pub start: Option<Timestamp>,
	pub hold_until: Option<Timestamp>,
	/// Its calendar's; `None` for a place in none.
	pub time_zone: Option<TimeZone>,
	/// The place's, from its settings: how a visitor changes or cancels.
	pub phone: Option<String>,
}

impl Panel {
	/// The token a pay link names a lead by: `base64url(brand/lead).base64url(MAC)`.
	pub fn pay_token(&self, brand: &BrandId, lead: &LeadId) -> String {
		let subject = format!("{brand}/{lead}");
		let tag = self.key.pay_mac(subject.as_bytes()).finalize().into_bytes();
		format!("{}.{}", URL_SAFE_NO_PAD.encode(&subject), URL_SAFE_NO_PAD.encode(&tag[..TAG]))
	}

	/// The lead a token names; `None` for one this panel did not make.
	pub fn paying(&self, token: &str) -> Option<(BrandId, LeadId)> {
		let (subject, tag) = token.split_once('.')?;
		// Not base64, not a pair of ids: no token of ours, and nothing to tell the caller.
		let subject = String::from_utf8(URL_SAFE_NO_PAD.decode(subject).ok()?).ok()?;
		let tag = URL_SAFE_NO_PAD.decode(tag).ok()?;
		if tag.len() != TAG || self.key.pay_mac(subject.as_bytes()).verify_truncated_left(&tag).is_err() {
			return None;
		}
		let (brand, lead) = subject.split_once('/')?;
		Some((BrandId::parse(brand).ok()?, LeadId::parse(lead).ok()?))
	}

	/// The deposit a lead's slot waits for, while its hold runs.
	pub async fn held_deposit(&self, brand: &BrandId, lead: &LeadId, now: Timestamp) -> eyre::Result<Option<Held>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection")?;
		let Some(row) = reads::lead(&mut conn, brand, lead).await? else { return Ok(None) };
		let b = &row.booking;
		let Some(hold_until) = b.hold_until.filter(|h| b.status == BookingStatus::Held && *h > now) else {
			return Ok(None);
		};
		let slug = row.location_id.as_deref().ok_or_else(|| eyre::eyre!("held lead {brand}/{lead} has no place"))?;
		let calendar = calendars::of_place(&mut conn, brand, slug)
			.await?
			.ok_or_else(|| eyre::eyre!("held lead {brand}/{lead}: its place {slug} is in no calendar"))?;
		let prepay = calendar
			.settings
			.prepay
			.ok_or_else(|| eyre::eyre!("held lead {brand}/{lead}: calendar {} asks no deposit any more", calendar.id))?;
		Ok(Some(Held { prepay, hold_until }))
	}

	/// A lead's slot and how to reach its place, for the page a visitor comes back to.
	pub async fn deposit_page(&self, brand: &BrandId, lead: &LeadId) -> eyre::Result<Option<Page>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection")?;
		let Some(row) = reads::lead(&mut conn, brand, lead).await? else { return Ok(None) };
		let (mut time_zone, mut phone) = (None, None);
		if let Some(slug) = &row.location_id {
			if let Some(c) = calendars::of_place(&mut conn, brand, slug).await? {
				time_zone = Some(grid(&c)?.tz);
			}
			let place = places::place(&mut conn, brand, &LocationId::parse(slug).wrap_err("a stored place")?).await?;
			phone = place.settings.and_then(|s| s.settings.get("phone").and_then(Value::as_str).map(str::to_owned));
		}
		Ok(Some(Page {
			status: row.booking.status,
			start: row.booking.start_at,
			hold_until: row.booking.hold_until,
			time_zone,
			phone,
		}))
	}

	/// Journals a deposit paid, and what became of its slot (see the module).
	pub async fn deposit_paid(&self, p: &Payment, now: Timestamp) -> eyre::Result<Settled> {
		let id = |what: &[u8]| crate::derived_id(what, &[p.event.as_bytes()]);
		let (paid_id, reheld_id, refund_id) = (id(b"sa-panel/deposit-paid/v1/"), id(b"sa-panel/deposit-reheld/v1/"), id(b"sa-panel/deposit-refunded/v1/"));
		let (brand, lead) = (&p.brand, &p.lead);
		let mut tx = self.store.begin_write().await?;
		// Its events are dated after the lead's last: a redelivery is known by its id alone.
		if events::exists(&mut tx, paid_id).await? {
			return Ok(if events::exists(&mut tx, refund_id).await? {
				Settled::Refund { key: refund_id }
			} else {
				Settled::Duplicate
			});
		}
		let current = reads::lead(&mut tx, brand, lead)
			.await?
			.ok_or_else(|| eyre::eyre!("a deposit paid for lead {brand}/{lead}, which the panel does not have"))?;
		let b = &current.booking;
		let at = now.max(current.last_event_at + SignedDuration::from_micros(1));
		let own = |id: Uuid, at: Timestamp, r#type: &str, properties: Value| {
			json!({
				"id": id.to_string(),
				"schema": SCHEMA,
				"type": r#type,
				"typeVersion": 1,
				"occurredAt": at.to_string(),
				"source": {"kind": "booking", "id": "stripe"},
				"subject": subject_of(&current),
				"properties": properties,
			})
		};
		let money = json!({"externalRef": p.external_ref, "amountCents": p.amount_cents, "currency": p.currency});
		let paid_at = at + SignedDuration::from_micros(1);
		match self.write_own_in(&mut tx, own(paid_id, paid_at, "booking.paid", money.clone()), now).await? {
			Ok((Outcome::Accepted { .. }, _)) => {}
			Ok((other, _)) => eyre::bail!("deposit {} for {brand}/{lead} not journaled: {other:?}", p.event),
			Err(e) => eyre::bail!("deposit {} for {brand}/{lead} refused: {e}", p.event),
		}
		let held = b.status == BookingStatus::Held;
		let running = held && b.hold_until.is_some_and(|h| h > now);
		let lapsed = b.provider == Some(Provider::Native)
			&& match b.status {
				BookingStatus::Held => !running,
				BookingStatus::Canceled => calendars::closed_by(&mut tx, brand, lead).await?.as_deref() == Some(SourceKind::Booking.as_str()),
				_ => false,
			};
		let given_back = match (lapsed, b.worker, b.start_at, b.end_at, &current.location_id) {
			(true, Some(worker), Some(start), Some(end), Some(slug)) if start > now => match calendars::of_place(&mut tx, brand, slug).await? {
				Some(c) => {
					let g = grid(&c)?;
					let day = SignedDuration::from_hours(24);
					let busy = calendars::busy(&mut tx, &[worker], start - day, start + day, now, Some((brand.as_str(), lead.as_str()))).await?;
					active(&mut tx, c.id)
						.await?
						.iter()
						.find(|m| m.worker == worker)
						.is_some_and(|m| g.is_free(m, &busy, start))
						.then_some((worker, start, end))
				}
				None => None,
			},
			_ => None,
		};
		let rest = match given_back {
			_ if running => vec![],
			Some(_) if held => vec![],
			Some((worker, start, end)) => {
				let hold = (now + SignedDuration::from_mins(LIMITS.hold_minutes)).min(start - SignedDuration::from_micros(1));
				let assigned = json!({"workerId": worker, "startAt": start.to_string(), "endAt": end.to_string(), "holdUntil": hold.to_string()});
				vec![own(reheld_id, at, "booking.assigned", assigned)]
			}
			None => {
				let mut rest = vec![own(refund_id, paid_at + SignedDuration::from_micros(1), "booking.refunded", money)];
				if let (true, Some(until)) = (held, b.hold_until) {
					rest.push(lapse(brand.as_str(), lead.as_str(), until));
				}
				rest
			}
		};
		for raw in rest {
			match self.write_own_in(&mut tx, raw, now).await? {
				Ok((Outcome::Accepted { .. } | Outcome::Duplicate, _)) => {}
				Ok((other, _)) => eyre::bail!("deposit {} for {brand}/{lead}: an event not journaled: {other:?}", p.event),
				Err(e) => eyre::bail!("deposit {} for {brand}/{lead}: an event refused: {e}", p.event),
			}
		}
		let after = reads::lead(&mut tx, brand, lead).await?.ok_or_else(|| eyre::eyre!("lead {brand}/{lead} just paid for"))?;
		if running || given_back.is_some() {
			eyre::ensure!(
				after.booking.status == BookingStatus::Booked,
				"deposit {} left {brand}/{lead} {:?}, not booked",
				p.event,
				after.booking.status
			);
			tx.commit().await.wrap_err("committing a deposit")?;
			tracing::info!(%brand, %lead, late = !running, "deposit paid: booked");
			return Ok(Settled::Booked);
		}
		eyre::ensure!(after.booking.status != BookingStatus::Held, "deposit {} refunded with {brand}/{lead} still held", p.event);
		tx.commit().await.wrap_err("committing a deposit")?;
		tracing::warn!(%brand, %lead, status = after.booking.status.as_str(), "deposit paid for a slot not held for it: refunded");
		Ok(Settled::Refund { key: refund_id })
	}
}
