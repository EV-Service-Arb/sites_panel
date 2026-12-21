//! The registered event types, typed. A [`Fact`] is what an event says once its properties
//! have been checked against `type@type_version`; the checks that need the subject (a lead
//! event without a lead) are here too.

use std::{collections::BTreeMap, fmt};

use jiff::{Timestamp, civil::Date};

use crate::{
	Invalid,
	booking::{BookingMatch, Closed, DayPart, NoShowDecision, PhotoRole, Provider, Step},
	event::Subject,
	experiment::{Declaration, Patch},
	pricing::InputId,
	routing::{PostalCode, Why},
};

pub const LIMITS: Limits = Limits {
	analytics_id: "^[A-Za-z0-9._:-]{1,128}$",
	message_ref: "^[A-Z]{2,4}-[0-9A-HJKMNP-TV-Z]{4,8}$",
	postal_code: crate::routing::LIMITS.postal_code,
	locale: "^[a-z]{2}$",
	max_estimate_inputs: MAX_ESTIMATE_INPUTS,
	max_brand_name: MAX_BRAND_NAME,
};

const MAX_BRAND_NAME: usize = 60;

/// The most estimate inputs one lead may carry.
pub const MAX_ESTIMATE_INPUTS: usize = 12;

/// Free text a person typed: bounded, so a source cannot park a document in the journal.
const MAX_TEXT: usize = 1000;

/// ISO 4217 code: three uppercase letters.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Currency(String);

impl Currency {
	pub fn parse(field: &str, raw: &str) -> Result<Self, Invalid> {
		if raw.len() == 3 && raw.bytes().all(|b| b.is_ascii_uppercase()) {
			Ok(Self(raw.to_owned()))
		} else {
			Err(Invalid::new(format!("{field} is not an ISO 4217 code like \"EUR\"")))
		}
	}

	pub fn as_str(&self) -> &str {
		&self.0
	}
}

impl fmt::Display for Currency {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.write_str(&self.0)
	}
}

vocabulary! {
	/// How a payment was made.
	pub enum PaymentMethod, "method is not one of cash, card, stripe" {
		Cash => "cash",
		/// A card on site, on the worker's terminal.
		Card => "card",
		/// A Stripe link.
		Stripe => "stripe",
	}
}

/// The shapes of what a lead's events carry besides their vocabularies.
#[derive(Clone, Copy, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Limits {
	/// [`AnalyticsId`].
	pub analytics_id: &'static str,
	/// [`MessageRef`].
	pub message_ref: &'static str,
	/// [`PostalCode`].
	pub postal_code: &'static str,
	/// [`CustomerLocale`].
	pub locale: &'static str,
	/// `estimate_inputs`' pairs, at most.
	pub max_estimate_inputs: usize,
	/// [`brand_name`], in characters.
	pub max_brand_name: usize,
}

/// An amount in minor units (cents) of its currency.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Money {
	pub minor: i64,
	pub currency: Currency,
}

vocabulary! {
	/// How a lead came in.
	pub enum LeadChannel, "properties.channel is not one of form, phone_inbound, callback, whatsapp, telegram" {
		/// The landing's form.
		Form => "form",
		/// A call that bypassed the form, entered by the operator (spec §10a).
		PhoneInbound => "phone_inbound",
		/// The landing's "call me back" request: the customer left a number to be called on.
		Callback => "callback",
		/// The customer chose to write on WhatsApp (MESSENGER-CHANNELS-SPEC §1): the landing's
		/// prefilled message, or a conversation a bot or an operator saw start there.
		Whatsapp => "whatsapp",
		/// The customer chose the brand's Telegram bot (`t.me/<bot>?start=<ref>`).
		Telegram => "telegram",
	}
}

impl LeadChannel {
	/// The channels a landing sends: the panel's `phone_inbound` is for the calls it records.
	pub const SITE: [Self; 4] = [Self::Form, Self::Callback, Self::Whatsapp, Self::Telegram];

	/// The messenger it came through, for the two that are one.
	pub fn messenger(self) -> Option<Messenger> {
		match self {
			Self::Whatsapp => Some(Messenger::Whatsapp),
			Self::Telegram => Some(Messenger::Telegram),
			Self::Form | Self::PhoneInbound | Self::Callback => None,
		}
	}
}

vocabulary! {
	/// A messenger the customer writes the brand on.
	pub enum Messenger, "properties.channel is not one of whatsapp, telegram" {
		Whatsapp => "whatsapp",
		Telegram => "telegram",
	}
}

/// The reference a customer carries into a messenger (MESSENGER-CHANNELS-SPEC §1):
/// `<PREFIX>-<code>`, a brand's 2–4 capital letters and 4–8 of Crockford's base32 without
/// I, L, O, U (`AQ-7K3F`). Made by the landing's form, so not unique: a brand's newest lead
/// carrying it is the one it names. Not PII.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct MessageRef(String);

impl MessageRef {
	pub fn parse(raw: &str) -> Result<Self, Invalid> {
		let crockford = |b: u8| b.is_ascii_digit() || (b.is_ascii_uppercase() && !matches!(b, b'I' | b'L' | b'O' | b'U'));
		let ok = raw
			.split_once('-')
			.is_some_and(|(prefix, code)| (2..=4).contains(&prefix.len()) && prefix.bytes().all(|b| b.is_ascii_uppercase()) && (4..=8).contains(&code.len()) && code.bytes().all(crockford));
		if ok {
			Ok(Self(raw.to_owned()))
		} else {
			Err(Invalid::new("properties.message_ref is not like \"AQ-7K3F\": 2–4 of A-Z, a dash, 4–8 of Crockford base32"))
		}
	}

	/// A ref as a person types or pastes it — `Réf. AQ-7K3F`, `ref aq 7k3f`, `AQ 7K3F` — in the
	/// form the landing made it: the label dropped, upper case, a dash between the prefix and the
	/// code, and in the code Crockford's look-alikes read as Crockford reads them (O is 0, I and
	/// L are 1). `@evinvest/sites-contract`'s `messageRefOf` normalises the same way
	/// (`contracts/vectors/message-ref.json`).
	pub fn from_typed(raw: &str) -> Result<Self, Invalid> {
		let upper = raw.trim().to_uppercase();
		let text = ["RÉFÉRENCE", "REFERENCE", "RÉF", "REF"]
			.iter()
			.find_map(|label| {
				let rest = upper.strip_prefix(label)?;
				let after = rest.strip_prefix(['.', ':', '#']).unwrap_or(rest);
				// A label is followed by punctuation or a space, else it is the ref's own prefix.
				(after.len() < rest.len() || rest.starts_with(char::is_whitespace)).then_some(after)
			})
			.unwrap_or(&upper)
			.trim();
		// As `^([A-Z]{2,4})[\s-]*([0-9A-Z]{4,8})$` matches, `messageRefOf`'s: the longest prefix
		// that leaves a code, so "AQKXYZ" is AQ-KXYZ.
		let split = (2..=4).rev().find_map(|n| {
			let prefix = text.get(..n).filter(|p| p.bytes().all(|b| b.is_ascii_uppercase()))?;
			let code = text.get(n..)?.trim_start_matches(|c: char| c == '-' || c.is_whitespace());
			((4..=8).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_digit() || b.is_ascii_uppercase())).then_some((prefix, code))
		});
		let Some((prefix, code)) = split else {
			return Self::parse(text);
		};
		let code: String = code
			.chars()
			.map(|c| match c {
				'O' => '0',
				'I' | 'L' => '1',
				c => c,
			})
			.collect();
		Self::parse(&format!("{prefix}-{code}"))
	}

	pub fn as_str(&self) -> &str {
		&self.0
	}
}

impl fmt::Display for MessageRef {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.write_str(&self.0)
	}
}

vocabulary! {
	/// Why a landing's antispam doubted a lead it still sent: it may be a person, so it is kept
	/// and shown, marked. A lead the honeypot caught never arrives, so it has no mark here.
	pub enum LeadSuspect, "properties.suspect is not one of rate_limited, too_fast" {
		/// The visitor's address sent more than the landing allows in its window.
		RateLimited => "rate_limited",
		/// The form came back sooner after it was shown than a person types.
		TooFast => "too_fast",
	}
}

vocabulary! {
	/// Which of a landing's flows a lead came through (FORM-VARIANTS-SPEC): a quote asked for, a
	/// price estimated from what the visitor picked, or a fixed price for a well-defined job.
	pub enum LeadFlow, "properties.flow is not one of quote, estimate, fixed" {
		Quote => "quote",
		Estimate => "estimate",
		Fixed => "fixed",
	}
}

impl LeadFlow {
	/// Whether the landing showed the visitor a price in this flow, and so must say which.
	pub fn is_priced(self) -> bool {
		match self {
			Self::Estimate | Self::Fixed => true,
			Self::Quote => false,
		}
	}
}

/// The price an estimate or a fixed-price flow showed: integer cents, EUR TTC (there is no
/// currency field yet), and the day the pricing model it came from took effect.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct QuotedPrice {
	pub cents: i64,
	pub valid_from: Date,
}

/// What a lead says of its flow and price. The default is a lead that says nothing of either:
/// what every landing sent before the flows.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LeadOffer {
	pub flow: Option<LeadFlow>,
	/// Set exactly when the flow is priced.
	pub price: Option<QuotedPrice>,
	/// What the visitor picked for an estimate, input id → value id; empty for any other flow.
	/// Slugs, never free text: no PII.
	pub estimate_inputs: BTreeMap<InputId, InputId>,
}

impl LeadOffer {
	/// `lead.created`'s `flow`, `quoted_cents`, `pricing_valid_from` and `estimate_inputs`:
	/// the price both or neither, and exactly when the flow is priced; inputs with an
	/// estimate only.
	pub fn parse(flow: Option<&str>, quoted_cents: Option<i64>, valid_from: Option<&str>, inputs: impl IntoIterator<Item = (String, String)>) -> Result<Self, Invalid> {
		let flow = flow.map(LeadFlow::parse).transpose()?;
		let price = match (quoted_cents, valid_from) {
			(None, None) => None,
			(Some(cents), Some(day)) => {
				if cents < 0 {
					return Err(Invalid::new("properties.quoted_cents is negative"));
				}
				Some(QuotedPrice {
					cents,
					valid_from: rfc3339_date(day).ok_or_else(|| Invalid::new("properties.pricing_valid_from is not a date like \"2026-10-01\""))?,
				})
			}
			_ => return Err(Invalid::new("properties.quoted_cents and properties.pricing_valid_from go together")),
		};
		match (flow.is_some_and(LeadFlow::is_priced), price.is_some()) {
			(true, false) => return Err(Invalid::new("properties.quoted_cents and properties.pricing_valid_from are required with flow estimate or fixed")),
			(false, true) => return Err(Invalid::new("properties.quoted_cents and properties.pricing_valid_from are only for flow estimate or fixed")),
			_ => {}
		}
		let inputs: BTreeMap<String, String> = inputs.into_iter().collect();
		if !inputs.is_empty() && flow != Some(LeadFlow::Estimate) {
			return Err(Invalid::new("properties.estimate_inputs is only for flow estimate"));
		}
		if inputs.len() > MAX_ESTIMATE_INPUTS {
			return Err(Invalid::new(format!("properties.estimate_inputs holds more than {MAX_ESTIMATE_INPUTS} inputs")));
		}
		// The words, never the value: it may be anything a source put there.
		let estimate_inputs = inputs
			.iter()
			.map(|(k, v)| Ok((InputId::parse(k)?, InputId::parse(v)?)))
			.collect::<Result<_, Invalid>>()
			.map_err(|_| Invalid::new("properties.estimate_inputs keys and values are 1–40 of [a-z0-9_-]"))?;
		Ok(Self { flow, price, estimate_inputs })
	}
}

/// The `distinct_id` a landing's analytics beacon gave the visitor who sent a form: 1–128 of
/// `[A-Za-z0-9._:-]` (a UUID from `crypto.randomUUID()`, or the beacon's fallback). A random
/// id, not PII; PostHog knows the visit by it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AnalyticsId(String);
impl AnalyticsId {
	pub fn parse(raw: &str) -> Result<Self, Invalid> {
		let ok = (1..=128).contains(&raw.len()) && raw.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'-'));
		if ok {
			Ok(Self(raw.to_owned()))
		} else {
			Err(Invalid::new("properties.analytics_id is not 1–128 of [A-Za-z0-9._:-]"))
		}
	}

	pub fn as_str(&self) -> &str {
		&self.0
	}
}

checked_str! {
	/// The language of the page a lead was sent from, ISO 639-1: what its customer is written to in.
	pub struct CustomerLocale, pattern = "^[a-z]{2}$", example = "fr", refused = "properties.locale is not an ISO 639-1 language like \"fr\"",
	|s| s.len() == 2 && s.bytes().all(|b| b.is_ascii_lowercase())
}

/// A brand as its landing names it to customers: one line of 1–60 characters.
pub fn brand_name(raw: &str) -> Result<String, Invalid> {
	let n = raw.trim();
	if (1..=MAX_BRAND_NAME).contains(&n.chars().count()) && !n.chars().any(char::is_control) {
		Ok(n.to_owned())
	} else {
		Err(Invalid::new(format!("properties.name is one line of 1–{MAX_BRAND_NAME} characters")))
	}
}

/// What a registered event says.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Fact {
	LeadCreated {
		channel: LeadChannel,
		entered_by: Option<String>,
		/// Set when the landing's antispam doubted it; `None` for an ordinary lead.
		suspect: Option<LeadSuspect>,
		/// Its flow and the price it was shown; empty from a landing before the flows.
		offer: LeadOffer,
		/// The landing's analytics `distinct_id` when the form was sent ([`AnalyticsId`]).
		analytics_id: Option<AnalyticsId>,
		/// The reference the customer carries into a messenger ([`MessageRef`]).
		message_ref: Option<MessageRef>,
		/// Where the job is: what routes it to a worker covering it.
		postal_code: Option<PostalCode>,
		locale: Option<CustomerLocale>,
	},
	/// The customer actually wrote the brand on a messenger (`lead.messaged`). Its subject
	/// names the lead, or the ref does and the panel finds the lead as it journals the event.
	LeadMessaged {
		channel: Messenger,
		message_ref: Option<MessageRef>,
	},
	LeadContacted {
		channel: Option<ContactChannel>,
	},
	LeadQuoted {
		quote: Option<Money>,
	},
	JobWon,
	LeadLost {
		reason: LostReason,
		note: Option<String>,
	},
	JobCompleted,
	PaymentReceived {
		billed: Money,
		commission: i64,
		/// `None`: entered before payments said how.
		method: Option<PaymentMethod>,
	},
	CallAttempted,
	CallLogged {
		outcome: CallOutcome,
		attempt_id: Option<String>,
	},
	/// A day's count from the retired PostHog import (`site.metrics`, `contact.metrics`,
	/// `experiment.metrics`): still read, so a journal from before keeps passing the registry
	/// and a rebuild does not fail on it, but nothing is projected from it. PostHog itself is
	/// where those counts are looked at now.
	RetiredCount,
	/// What a brand's landing declares of its experiments at start: about no lead.
	ExperimentsDeclared(Vec<Declaration>),
	/// The brand's name, as its landing declares it at start.
	BrandDeclared {
		name: String,
	},
	/// An admin's change to one experiment of the brand; `by` names them as the screens show it
	/// ([`crate::experiment::label`]).
	ExperimentConfigured {
		patch: Patch,
		by: String,
	},
	/// The site asked for a slot through `provider` (`booking.requested`); `native`: this one.
	BookingRequested {
		provider: Provider,
		preferred_date: Option<Date>,
		preferred_part: Option<DayPart>,
		start_at: Option<Timestamp>,
	},
	/// A worker given a lead's slot (`booking.assigned`): by the panel as it journaled a
	/// `native` request, or by an operator. Held until paid when `hold_until` is set.
	BookingAssigned {
		worker_id: i64,
		start_at: Timestamp,
		end_at: Timestamp,
		hold_until: Option<Timestamp>,
		/// The panel's pick: why this worker. `None`: an operator's, or a deposit's slot given back.
		routing: Option<Why>,
	},
	/// A held slot's deposit paid (`booking.paid`): the payment provider's id of it.
	BookingPaid {
		external_ref: String,
		amount: Money,
	},
	/// A deposit given back (`booking.refunded`): paid for a slot no longer held for it.
	BookingRefunded {
		external_ref: String,
		amount: Money,
	},
	/// A provider's booking, booked or moved (`booking.created`). `matched` is set exactly
	/// when the subject names a lead.
	BookingCreated {
		provider: Provider,
		external_ref: String,
		start_at: Timestamp,
		end_at: Option<Timestamp>,
		matched: Option<BookingMatch>,
		version: String,
		booked_at: Option<Timestamp>,
	},
	/// A provider's booking canceled (`booking.canceled`).
	BookingCanceled {
		provider: Provider,
		external_ref: String,
		version: String,
	},
	/// An operator's slot (`booking.set`).
	BookingSet {
		start_at: Timestamp,
		end_at: Option<Timestamp>,
	},
	/// An operator closed a booked slot (`booking.status_changed`).
	BookingStatusChanged(Closed),
	/// An operator took the slot away (`booking.cleared`).
	BookingCleared,
	/// An operator joined a provider's booking to the subject's lead (`booking.attached`).
	BookingAttached {
		provider: Provider,
		external_ref: String,
	},
	/// The worker on the way, with when they will be there, or on site (`booking.progressed`).
	BookingProgressed {
		step: Step,
		eta_at: Option<Timestamp>,
	},
	/// The worker phoned the customer from the app (`booking.called`).
	BookingCalled,
	/// A photo of the job, stored apart under its id (`booking.photo_added`).
	BookingPhotoAdded {
		photo_id: uuid::Uuid,
		role: PhotoRole,
	},
	/// What an operator made of a no-show (`booking.no_show_decided`).
	BookingNoShowDecided(NoShowDecision),
	/// A held slot held longer, or shorter (`booking.hold_extended`).
	BookingHoldExtended {
		hold_until: Timestamp,
	},
}
impl Fact {
	/// A slot: an end, if there is one, after its start.
	pub fn slot(start: &str, end: Option<&str>) -> Result<(Timestamp, Option<Timestamp>), Invalid> {
		let start = instant("properties.start_at", start)?;
		let end = end.map(|e| instant("properties.end_at", e)).transpose()?;
		if end.is_some_and(|e| e <= start) {
			return Err(Invalid::new("properties.end_at is not after properties.start_at"));
		}
		Ok((start, end))
	}

	/// `booking.assigned`: a worker id, a slot that ends after it starts, a hold that lapses
	/// before the slot, and a why that names the worker.
	pub fn assigned(worker_id: i64, start: &str, end: &str, hold_until: Option<&str>, routing: Option<Why>) -> Result<Self, Invalid> {
		if worker_id < 1 {
			return Err(Invalid::new("properties.worker_id is not a worker's id"));
		}
		let (start_at, end_at) = Self::slot(start, Some(end))?;
		let end_at = end_at.ok_or_else(|| Invalid::new("properties.end_at is required"))?;
		let hold_until = hold_until.map(|h| instant("properties.hold_until", h)).transpose()?;
		if hold_until.is_some_and(|h| h >= start_at) {
			return Err(Invalid::new("properties.hold_until is not before properties.start_at"));
		}
		if let Some(why) = &routing {
			why.check(worker_id)?;
		}
		Ok(Self::BookingAssigned {
			worker_id,
			start_at,
			end_at,
			hold_until,
			routing,
		})
	}

	/// `booking.paid` and `booking.refunded`: the payment's id in the provider's shape, and an
	/// amount above zero.
	pub fn deposit(external_ref: &str, amount: i64, currency: &str) -> Result<(String, Money), Invalid> {
		if !crate::booking::is_external_ref(external_ref) {
			return Err(Invalid::new("properties.external_ref is not 1–1024 of [A-Za-z0-9._:-]"));
		}
		if amount < 1 {
			return Err(Invalid::new("properties.amount_cents is not above zero"));
		}
		let amount = Money {
			minor: amount,
			currency: Currency::parse("properties.currency", currency)?,
		};
		Ok((external_ref.to_owned(), amount))
	}

	/// A provider's booking: an adapter's provider, and its id and revision in their shapes.
	pub fn external(provider: &str, external_ref: &str, version: Option<&str>) -> Result<(Provider, String, String), Invalid> {
		let provider = Provider::parse(provider).map_err(|e| Invalid::new(format!("properties.{e}")))?;
		if !provider.has_adapter() {
			return Err(Invalid::new("properties.provider is not one with an adapter: google_calendar, cal_com"));
		}
		if !crate::booking::is_external_ref(external_ref) {
			return Err(Invalid::new("properties.external_ref is not 1–1024 of [A-Za-z0-9._:-]"));
		}
		let version = version.unwrap_or("-");
		if !crate::booking::is_version(version) {
			return Err(Invalid::new("properties.version is not 1–256 printable ASCII"));
		}
		Ok((provider, external_ref.to_owned(), version.to_owned()))
	}

	/// `lead.quoted`: both or neither of amount and currency.
	pub fn quote(amount: Option<i64>, currency: Option<&str>) -> Result<Option<Money>, Invalid> {
		match (amount, currency) {
			(None, None) => Ok(None),
			(Some(minor), Some(c)) => {
				if minor < 0 {
					return Err(Invalid::new("properties.amount is negative"));
				}
				Ok(Some(Money {
					minor,
					currency: Currency::parse("properties.currency", c)?,
				}))
			}
			_ => Err(Invalid::new("properties.amount and properties.currency go together")),
		}
	}

	/// `lead.lost`.
	pub fn lost(reason: &str, note: Option<String>) -> Result<Self, Invalid> {
		Ok(Self::LeadLost {
			reason: LostReason::parse(reason).map_err(|e| Invalid::new(format!("properties.{}", e.0)))?,
			note: bounded("properties.note", note)?,
		})
	}

	/// `booking.progressed`: an ETA exactly when on the way.
	pub fn progressed(step: &str, eta_at: Option<&str>) -> Result<Self, Invalid> {
		let step = Step::parse(step).map_err(|e| Invalid::new(format!("properties.{}", e.0)))?;
		if (step == Step::OnTheWay) != eta_at.is_some() {
			return Err(Invalid::new("properties.eta_at is required on_the_way, and only there"));
		}
		Ok(Self::BookingProgressed {
			step,
			eta_at: eta_at.map(|e| instant("properties.eta_at", e)).transpose()?,
		})
	}

	/// `payment.received`: `0 ≤ commission ≤ billed`.
	pub fn payment(billed: i64, commission: i64, currency: &str, method: Option<&str>) -> Result<Self, Invalid> {
		if billed < 0 {
			return Err(Invalid::new("properties.billed is negative"));
		}
		if !(0..=billed).contains(&commission) {
			return Err(Invalid::new("properties.commission is not between 0 and billed"));
		}
		Ok(Self::PaymentReceived {
			billed: Money {
				minor: billed,
				currency: Currency::parse("properties.currency", currency)?,
			},
			commission,
			method: method.map(|m| PaymentMethod::parse(m).map_err(|e| Invalid::new(format!("properties.{}", e.0)))).transpose()?,
		})
	}

	/// What the fact needs to know about its subject: every lead type is about a lead, and
	/// the job types about a job too; a count is about no one, an experiment about its brand.
	pub fn check_subject(&self, subject: &Subject) -> Result<(), Invalid> {
		/// What a type needs of its subject.
		enum Needs {
			Lead,
			/// A lead, or a ref the panel finds it by.
			LeadOrRef,
			LeadAndJob,
			NoLeadNoJob,
			BrandOnly,
			/// A provider's booking, matched to a lead or not yet (checked above).
			Anything,
		}
		// A provider's booking may not be matched to a lead yet; when it is, it says how.
		if let Self::BookingCreated { matched, .. } = self {
			if matched.is_some() != subject.lead_id.is_some() {
				return Err(Invalid::new("properties.match is set exactly when subject.lead_id is"));
			}
			if *matched == Some(BookingMatch::Manual) {
				return Err(Invalid::new("properties.match is ref or contact: an operator attaches with booking.attached"));
			}
		}
		let needs = match self {
			Self::JobWon | Self::JobCompleted => Needs::LeadAndJob,
			Self::LeadCreated { .. }
			| Self::LeadContacted { .. }
			| Self::LeadQuoted { .. }
			| Self::LeadLost { .. }
			| Self::PaymentReceived { .. }
			| Self::CallAttempted
			| Self::CallLogged { .. }
			| Self::BookingRequested { .. }
			| Self::BookingAssigned { .. }
			| Self::BookingPaid { .. }
			| Self::BookingRefunded { .. }
			| Self::BookingSet { .. }
			| Self::BookingStatusChanged(_)
			| Self::BookingCleared
			| Self::BookingAttached { .. }
			| Self::BookingProgressed { .. }
			| Self::BookingCalled
			| Self::BookingPhotoAdded { .. }
			| Self::BookingNoShowDecided(_)
			| Self::BookingHoldExtended { .. } => Needs::Lead,
			Self::LeadMessaged { message_ref, .. } if message_ref.is_some() => Needs::LeadOrRef,
			Self::LeadMessaged { .. } => Needs::Lead,
			Self::BookingCreated { .. } | Self::BookingCanceled { .. } => Needs::Anything,
			Self::RetiredCount => Needs::NoLeadNoJob,
			Self::ExperimentsDeclared(_) | Self::ExperimentConfigured { .. } | Self::BrandDeclared { .. } => Needs::BrandOnly,
		};
		match needs {
			Needs::NoLeadNoJob if subject.lead_id.is_some() || subject.job_id.is_some() => Err(Invalid::new("a count names no lead and no job")),
			Needs::BrandOnly if subject.location_id.is_some() || subject.lead_id.is_some() || subject.job_id.is_some() =>
				Err(Invalid::new("this type is the brand's: subject names no location, lead or job")),
			Needs::Lead if matches!(self, Self::LeadMessaged { .. }) && subject.lead_id.is_none() =>
				Err(Invalid::new("subject.lead_id or properties.message_ref is required for lead.messaged")),
			Needs::Lead | Needs::LeadAndJob if subject.lead_id.is_none() => Err(Invalid::new("subject.lead_id is required for this type")),
			Needs::LeadAndJob if subject.job_id.is_none() => Err(Invalid::new("subject.job_id is required for this type")),
			Needs::Lead | Needs::LeadOrRef | Needs::LeadAndJob | Needs::NoLeadNoJob | Needs::BrandOnly | Needs::Anything => Ok(()),
		}
	}
}

/// An instant with its offset, `2026-10-06T14:30:00+02:00`: RFC 3339, nothing looser.
pub fn instant(field: &str, raw: &str) -> Result<Timestamp, Invalid> {
	// jiff takes a few spellings RFC 3339 does not (a space for the `T`); the `T` and a digit
	// after the seconds' colon are what is asked for.
	let shaped = raw.len() >= 20 && raw.as_bytes().get(10) == Some(&b'T');
	shaped
		.then(|| raw.parse::<Timestamp>().ok())
		.flatten()
		.ok_or_else(|| Invalid::new(format!("{field} is not an RFC 3339 instant like \"2026-10-06T14:30:00+02:00\"")))
}

/// `YYYY-MM-DD`, a real day.
pub fn day(field: &str, raw: &str) -> Result<Date, Invalid> {
	rfc3339_date(raw).ok_or_else(|| Invalid::new(format!("{field} is not a date like \"2026-10-06\"")))
}

/// Free text, trimmed; empty is none.
pub fn bounded(field: &str, text: Option<String>) -> Result<Option<String>, Invalid> {
	let Some(text) = text else { return Ok(None) };
	let text = text.trim();
	if text.chars().count() > MAX_TEXT {
		return Err(Invalid::new(format!("{field} is longer than {MAX_TEXT} characters")));
	}
	Ok((!text.is_empty()).then(|| text.to_owned()))
}

/// `YYYY-MM-DD`, a real day: RFC 3339's full-date, nothing looser.
fn rfc3339_date(raw: &str) -> Option<Date> {
	let b = raw.as_bytes();
	let shaped = b.len() == 10 && b[4] == b'-' && b[7] == b'-' && b.iter().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit());
	shaped.then(|| raw.parse().ok()).flatten()
}

vocabulary! {
	/// How the customer was reached.
	pub enum ContactChannel, "properties.channel is not one of phone, whatsapp, email, telegram, other" {
		Phone => "phone",
		Whatsapp => "whatsapp",
		Email => "email",
		Telegram => "telegram",
		Other => "other",
	}
}

vocabulary! {
	/// Why an operator says a lead was lost: the panel's words, kept few so the reports compare.
	/// The registry takes any slug (`lead.lost` events journaled before the list).
	pub enum LostReason, "reason is not one of too_expensive, no_answer, went_elsewhere, out_of_area, not_needed, spam, other" {
		TooExpensive => "too_expensive",
		NoAnswer => "no_answer",
		WentElsewhere => "went_elsewhere",
		OutOfArea => "out_of_area",
		NotNeeded => "not_needed",
		Spam => "spam",
		Other => "other",
	}
}

vocabulary! {
	/// The channels an operator takes a lead in by hand: a call, or a conversation a customer
	/// started on a messenger without the landing. A form and a callback are the landing's.
	pub enum ManualChannel, "channel is not one of phone_inbound, whatsapp, telegram" {
		PhoneInbound => "phone_inbound",
		Whatsapp => "whatsapp",
		Telegram => "telegram",
	}
}

impl From<ManualChannel> for LeadChannel {
	fn from(c: ManualChannel) -> Self {
		match c {
			ManualChannel::PhoneInbound => Self::PhoneInbound,
			ManualChannel::Whatsapp => Self::Whatsapp,
			ManualChannel::Telegram => Self::Telegram,
		}
	}
}

vocabulary! {
	/// How a call ended, as the operator tells it. Only what a person can know without
	/// telephony: no durations, no missed calls (spec §10.1).
	pub enum CallOutcome, "properties.outcome is not one of answered, no_answer, wrong_number, later" {
		Answered => "answered",
		NoAnswer => "no_answer",
		WrongNumber => "wrong_number",
		/// The customer asked to be called back.
		Later => "later",
	}
}

#[cfg(test)]
mod tests {
	use sa_wire::ids::BrandId;

	use super::*;
	use crate::ids::{JobId, LeadId};

	#[test]
	fn payments_and_quotes() {
		assert!(Fact::payment(12_000, 1_800, "EUR", None).is_ok());
		assert!(Fact::payment(12_000, 12_001, "EUR", None).is_err());
		assert!(Fact::payment(-1, 0, "EUR", None).is_err());
		assert!(Fact::payment(1, 0, "eur", None).is_err());
		assert_eq!(Fact::quote(None, None).unwrap(), None);
		assert!(Fact::quote(Some(1), None).is_err());
	}

	#[test]
	fn subjects() {
		let mut subject = Subject {
			brand_id: BrandId::parse("aquafix").unwrap(),
			location_id: None,
			lead_id: None,
			job_id: None,
		};
		assert!(Fact::CallAttempted.check_subject(&subject).is_err());
		subject.lead_id = Some(LeadId::parse("L-1").unwrap());
		assert!(Fact::CallAttempted.check_subject(&subject).is_ok());
		assert_eq!(Fact::JobWon.check_subject(&subject).unwrap_err().0, "subject.job_id is required for this type");
		subject.job_id = Some(JobId::parse("J-1").unwrap());
		assert!(Fact::JobWon.check_subject(&subject).is_ok());
	}

	#[test]
	fn a_lead_offer_is_priced_exactly_when_its_flow_is() {
		let none = std::iter::empty::<(String, String)>;
		let inputs = |n: usize| (0..n).map(|i| (format!("in-{i}"), "v_1".to_owned())).collect::<Vec<_>>();
		assert_eq!(LeadOffer::parse(None, None, None, none()).unwrap(), LeadOffer::default());
		assert_eq!(LeadOffer::parse(Some("quote"), None, None, none()).unwrap().flow, Some(LeadFlow::Quote));
		let estimate = LeadOffer::parse(Some("estimate"), Some(12_900), Some("2026-10-01"), inputs(12)).unwrap();
		assert_eq!(
			estimate.price,
			Some(QuotedPrice {
				cents: 12_900,
				valid_from: "2026-10-01".parse().unwrap()
			})
		);
		assert_eq!(estimate.estimate_inputs.len(), 12);
		assert!(LeadOffer::parse(Some("fixed"), Some(0), Some("2026-10-01"), none()).is_ok(), "a free job is a price");
		for (flow, cents, day, n, want) in [
			(Some("quote"), Some(100), Some("2026-10-01"), 0, "are only for flow estimate or fixed"),
			(None, Some(100), Some("2026-10-01"), 0, "are only for flow estimate or fixed"),
			(Some("estimate"), Some(100), None, 0, "go together"),
			(Some("estimate"), None, None, 0, "are required with flow estimate or fixed"),
			(Some("fixed"), None, None, 0, "are required with flow estimate or fixed"),
			(Some("fixed"), Some(100), Some("2026-10-01"), 1, "only for flow estimate"),
			(Some("quote"), None, None, 1, "only for flow estimate"),
			(Some("estimate"), Some(100), Some("2026-10-01"), 13, "more than 12"),
			(Some("estimate"), Some(-1), Some("2026-10-01"), 0, "negative"),
			(Some("estimate"), Some(100), Some("2026-10-01T00:00:00Z"), 0, "not a date"),
			(Some("estimate"), Some(100), Some("2026-02-30"), 0, "not a date"),
			(Some("Estimate"), None, None, 0, "not one of quote, estimate, fixed"),
		] {
			let e = LeadOffer::parse(flow, cents, day, inputs(n)).unwrap_err();
			assert!(e.0.contains(want), "{flow:?} {cents:?} {day:?} {n}: {e}");
		}
		for (k, v) in [("Zone", "a"), ("zone", ""), ("zone", "a b"), ("zone", &"a".repeat(41) as &str), ("zone", "+33600000000")] {
			let e = LeadOffer::parse(Some("estimate"), Some(1), Some("2026-10-01"), [(k.to_owned(), v.to_owned())]).unwrap_err();
			assert_eq!(e.0, "properties.estimate_inputs keys and values are 1–40 of [a-z0-9_-]", "{k:?} {v:?}");
		}
	}

	#[test]
	fn slots_and_external_bookings() {
		let (start, end) = Fact::slot("2026-10-06T14:30:00+02:00", Some("2026-10-06T15:30:00+02:00")).unwrap();
		assert_eq!((start.to_string(), end.unwrap().to_string()), ("2026-10-06T12:30:00Z".into(), "2026-10-06T13:30:00Z".into()));
		assert!(Fact::slot("2026-10-06T14:30:00+02:00", Some("2026-10-06T14:30:00+02:00")).is_err(), "an end at its start");
		for bad in ["2026-10-06 14:30:00Z", "2026-10-06", "tomorrow", "2026-10-06T14:30:00"] {
			assert!(Fact::slot(bad, None).is_err(), "{bad}");
		}
		assert!(Fact::external("google_calendar", "abc123", Some("\"etag\"")).is_ok());
		assert!(Fact::external("link", "abc123", None).is_err(), "a link has no adapter");
		assert!(Fact::external("google_calendar", "a b", None).is_err());

		let mut subject = Subject {
			brand_id: BrandId::parse("aquafix").unwrap(),
			location_id: None,
			lead_id: None,
			job_id: None,
		};
		let created = |matched| Fact::BookingCreated {
			provider: Provider::GoogleCalendar,
			external_ref: "e1".into(),
			start_at: start,
			end_at: None,
			matched,
			version: "v".into(),
			booked_at: None,
		};
		assert!(created(None).check_subject(&subject).is_ok(), "unmatched");
		assert!(created(Some(BookingMatch::Contact)).check_subject(&subject).is_err());
		subject.lead_id = Some(LeadId::parse("L-1").unwrap());
		assert!(created(Some(BookingMatch::Contact)).check_subject(&subject).is_ok());
		assert!(created(None).check_subject(&subject).is_err());
		assert!(created(Some(BookingMatch::Manual)).check_subject(&subject).is_err());
		assert!(Fact::BookingCleared.check_subject(&subject).is_ok());
	}

	#[test]
	fn message_refs() {
		for good in ["AQ-7K3F", "VF-0000", "ABCD-7K3F9ZZZ", "AQ-ABCDEFGH"] {
			assert_eq!(MessageRef::parse(good).unwrap().as_str(), good);
		}
		for bad in [
			"", "AQ7K3F", "A-7K3F", "ABCDE-7K3F", "aq-7K3F", "AQ-7k3f", "AQ-7K3", "AQ-7K3F7K3F7", "AQ-7K3I", "AQ-LOUX", "AQ-7K3F-1", "AQ_7K3F",
		] {
			assert!(MessageRef::parse(bad).is_err(), "{bad:?}");
		}
	}

	#[test]
	fn a_message_names_its_lead_or_its_ref() {
		let subject = Subject {
			brand_id: BrandId::parse("aquafix").unwrap(),
			location_id: None,
			lead_id: None,
			job_id: None,
		};
		let messaged = |r: Option<&str>| Fact::LeadMessaged {
			channel: Messenger::Telegram,
			message_ref: r.map(|r| MessageRef::parse(r).unwrap()),
		};
		assert!(messaged(Some("AQ-7K3F")).check_subject(&subject).is_ok(), "the panel finds the lead by the ref");
		assert_eq!(
			messaged(None).check_subject(&subject).unwrap_err().0,
			"subject.lead_id or properties.message_ref is required for lead.messaged"
		);
		let named = Subject {
			lead_id: Some(LeadId::parse("tg-1").unwrap()),
			..subject
		};
		assert!(messaged(None).check_subject(&named).is_ok());
		assert_eq!(LeadChannel::parse("whatsapp").unwrap().messenger(), Some(Messenger::Whatsapp));
		assert_eq!(LeadChannel::parse("callback").unwrap().messenger(), None);
		assert_eq!(
			LeadChannel::parse("sms").unwrap_err().0,
			"properties.channel is not one of form, phone_inbound, callback, whatsapp, telegram"
		);
	}

	#[test]
	fn analytics_ids() {
		for good in ["0192f1c2-7d1e-7b3a-9c4d-1a2b3c4d5e6f", "18f3a2b-9c1d2e3f", "a", &"x".repeat(128) as &str, "A.b_c:d-1"] {
			assert_eq!(AnalyticsId::parse(good).unwrap().as_str(), good);
		}
		for bad in ["", &"x".repeat(129) as &str, "a b", "a/b", "é", "+33 6 00"] {
			assert!(AnalyticsId::parse(bad).is_err(), "{bad:?}");
		}
	}

	#[test]
	fn a_lost_reason_is_one_of_the_panels_words() {
		assert!(Fact::lost("Too expensive", None).is_err());
		assert!(Fact::lost("x", None).is_err());
		assert!(Fact::lost("other", Some("a".repeat(1001))).is_err());
		assert_eq!(
			Fact::lost("other", Some("  ".into())).unwrap(),
			Fact::LeadLost {
				reason: LostReason::Other,
				note: None
			}
		);
	}
}
