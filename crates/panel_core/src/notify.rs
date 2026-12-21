//! What the conductor's Telegram is told of the sites (docs/ARCHITECTURE.md, Notifications):
//! the rules' names, what a message says and the buttons under it. Who gets it, when and how is
//! the conductor's.

use jiff::SignedDuration;
use sa_alerts::Rule;

use crate::{Invalid, fact::LeadSuspect};

/// A message's length, in characters, whatever went into it: well under Telegram's 4096.
pub const MAX_MESSAGE: usize = 3500;

/// Longest a customer's field may run in a message, in characters.
pub const MAX_NAME: usize = 80;

pub const MAX_PHONE: usize = 40;

pub const MAX_NEED: usize = 500;
/// The language the conductor's Telegram is handed the sites' texts in (`TELEGRAM_LOCALE`).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Locale {
	#[default]
	Ru,
	En,
}

impl std::str::FromStr for Locale {
	type Err = Invalid;

	fn from_str(s: &str) -> Result<Self, Invalid> {
		match s.trim() {
			"ru" => Ok(Self::Ru),
			"en" => Ok(Self::En),
			other => Err(Invalid::new(format!("TELEGRAM_LOCALE {other:?} is not one of ru, en"))),
		}
	}
}
/// A button under a lead's message.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Button {
	/// "Взял": the lead is contacted (`lead.contacted`).
	Take,
	/// "Не дозвонился": a call attempted and not answered (`call.attempted` + `call.logged`).
	NoAnswer,
}

impl Button {
	pub fn as_str(self) -> &'static str {
		match self {
			Self::Take => "take",
			Self::NoAnswer => "no_answer",
		}
	}

	/// The button [`Self::as_str`] names.
	pub fn from_name(name: &str) -> Option<Self> {
		[Self::Take, Self::NoAnswer].into_iter().find(|b| b.as_str() == name)
	}

	pub fn label(self, locale: Locale) -> &'static str {
		match (self, locale) {
			(Self::Take, Locale::Ru) => "Взял",
			(Self::Take, Locale::En) => "Taken",
			(Self::NoAnswer, Locale::Ru) => "Не дозвонился",
			(Self::NoAnswer, Locale::En) => "No answer",
		}
	}

	/// What the message says once pressed, before who pressed it: `"{pressed}: {name}"`.
	pub fn pressed(self, locale: Locale) -> &'static str {
		match (self, locale) {
			(Self::Take, Locale::Ru) => "Взял",
			(Self::Take, Locale::En) => "Taken by",
			(Self::NoAnswer, Locale::Ru) => "Не дозвонился",
			(Self::NoAnswer, Locale::En) => "No answer",
		}
	}

	/// The buttons a message keeps after this one was pressed: none once taken; "Take" still,
	/// after a call nobody answered.
	pub fn leaves(self) -> &'static [Button] {
		match self {
			Self::Take => &[],
			Self::NoAnswer => &[Self::Take],
		}
	}
}

/// A lead as a message shows it. The PII fields are set only for a role that sees PII.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LeadNote {
	pub brand: String,
	pub location: Option<String>,
	pub name: Option<String>,
	pub need: Option<String>,
	pub phone: Option<String>,
}

/// What a message is about.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Note {
	NewLead(LeadNote),
	/// A new lead the landing's antispam doubted: told under [`Rule::NewLead`] too, since it
	/// may be a person, but headed so nobody takes it for an ordinary one.
	SuspectLead {
		lead: LeadNote,
		suspect: LeadSuspect,
	},
	ContactOverdue {
		lead: LeadNote,
		waiting: SignedDuration,
	},
	/// A lead told of as new no longer waits: `waited` until its first contact, `None` when it was
	/// closed without one.
	LeadTaken {
		lead: LeadNote,
		waited: Option<SignedDuration>,
		/// Who contacted it, as the reads name them.
		by: Option<String>,
	},
	PaymentReceived {
		brand: String,
		lead: String,
		billed: i64,
		commission: i64,
		currency: String,
	},
	/// A slot booked, moved or canceled. `lead` is `None` for a provider's booking no lead was
	/// found for ("without a lead"); `slot` is already in the place's time; `worker`, who it is
	/// given to (our staff, not the customer: no PII).
	Booking {
		change: BookingChange,
		brand: String,
		lead: Option<LeadNote>,
		slot: Option<String>,
		provider: String,
		worker: Option<String>,
	},
	/// A deposit given back: paid for a slot no longer held for it. `slot` in the place's time.
	DepositRefunded {
		lead: LeadNote,
		slot: Option<String>,
		amount: i64,
		currency: String,
	},
	/// A slot given to a worker, moved, or canceled, as that worker is told of it. `slot` in the
	/// place's time.
	Job {
		change: BookingChange,
		lead: LeadNote,
		slot: Option<String>,
	},
	/// A slot given to another worker, as the worker who had it is told of it. `slot` in the place's time.
	JobTaken {
		lead: LeadNote,
		slot: Option<String>,
	},
	/// A booked job's worker not on site past its start, or the later `eta` they said. Times in
	/// the place's.
	JobLate {
		lead: LeadNote,
		slot: String,
		worker: String,
		eta: Option<String>,
	},
	/// A worker found nobody at the door. `deposit` paid for the slot, in minor units.
	NoShow {
		lead: LeadNote,
		slot: Option<String>,
		worker: Option<String>,
		deposit: Option<(i64, String)>,
	},
	InvoicePaid {
		amount: String,
		memo: String,
	},
	/// An invoice cancelled, or lapsed unpaid.
	InvoiceLost {
		amount: String,
		memo: String,
		expired: bool,
	},
	CalendarLost {
		brand: String,
		error: String,
	},
}
impl Note {
	pub fn rule(&self) -> Rule {
		match self {
			Self::NewLead(_) | Self::SuspectLead { .. } => Rule::NewLead,
			Self::ContactOverdue { .. } => Rule::ContactOverdue,
			Self::LeadTaken { .. } => Rule::LeadTaken,
			Self::Job { .. } | Self::JobTaken { .. } => Rule::Job,
			Self::JobLate { .. } => Rule::JobLate,
			Self::NoShow { .. } => Rule::NoShow,
			Self::PaymentReceived { .. } => Rule::PaymentReceived,
			Self::Booking { .. } | Self::DepositRefunded { .. } => Rule::Booked,
			Self::InvoicePaid { .. } => Rule::InvoicePaid,
			Self::InvoiceLost { .. } => Rule::InvoiceLost,
			Self::CalendarLost { .. } => Rule::CalendarLost,
		}
	}

	/// The buttons under it: the lead's two actions for the lead rules, none otherwise.
	pub fn buttons(&self) -> &'static [Button] {
		match self {
			Self::NewLead(_) | Self::SuspectLead { .. } | Self::ContactOverdue { .. } => &[Button::Take, Button::NoAnswer],
			Self::LeadTaken { .. }
			| Self::Job { .. }
			| Self::JobTaken { .. }
			| Self::JobLate { .. }
			| Self::NoShow { .. }
			| Self::PaymentReceived { .. }
			| Self::Booking { .. }
			| Self::DepositRefunded { .. }
			| Self::InvoicePaid { .. }
			| Self::InvoiceLost { .. }
			| Self::CalendarLost { .. } => &[],
		}
	}

	/// Plain text (sent without a parse mode, so nothing a customer typed is markup).
	pub fn text(&self, locale: Locale) -> String {
		self.render(locale).text
	}

	/// The text and its `code` entities: what a customer typed goes on one line of its own
	/// field, cleaned ([`one_line`]) and bounded, inside a `code` entity, so it can neither
	/// fake a line of ours ("Взял: …") nor turn into a link.
	pub fn render(&self, locale: Locale) -> Rendered {
		let ru = locale == Locale::Ru;
		let mut out = Rendered::default();
		match self {
			Self::NewLead(lead) => lead_text(&mut out, if ru { "Новая заявка" } else { "New lead" }, lead, locale),
			Self::SuspectLead { lead, suspect } => {
				let head = match (suspect, ru) {
					(LeadSuspect::RateLimited, true) => "Подозрительная заявка (антиспам: слишком много отправок)",
					(LeadSuspect::RateLimited, false) => "Suspect lead (antispam: too many submissions)",
					(LeadSuspect::TooFast, true) => "Подозрительная заявка (антиспам: форма заполнена слишком быстро)",
					(LeadSuspect::TooFast, false) => "Suspect lead (antispam: form filled too fast)",
				};
				lead_text(&mut out, head, lead, locale);
			}
			Self::ContactOverdue { lead, waiting } => {
				let mins = waiting.as_mins().max(0);
				let head = if ru {
					format!("Заявка ждёт звонка {mins} мин")
				} else {
					format!("Lead waiting for a call for {mins} min")
				};
				lead_text(&mut out, &head, lead, locale);
			}
			Self::LeadTaken { lead, waited, by } => {
				let by = by.as_deref().map(|by| one_line(by, 80));
				let head = match (waited.map(|w| w.as_mins().max(0)), by, ru) {
					(Some(mins), Some(by), true) => format!("Взял: {by}, через {mins} мин"),
					(Some(mins), Some(by), false) => format!("Taken by {by} after {mins} min"),
					(Some(mins), None, true) => format!("Заявку взяли через {mins} мин"),
					(Some(mins), None, false) => format!("Lead taken after {mins} min"),
					(None, _, true) => "Заявку закрыли без звонка".to_owned(),
					(None, _, false) => "Lead closed without a call".to_owned(),
				};
				lead_text(&mut out, &head, lead, locale);
			}
			Self::PaymentReceived {
				brand,
				lead,
				billed,
				commission,
				currency,
			} => {
				let (billed, commission) = (money(*billed), money(*commission));
				out.push(if ru { "Оплата получена\n" } else { "Payment received\n" });
				out.push(&format!("{brand} · "));
				out.code(lead);
				if ru {
					out.push(&format!("\nСумма: {billed} {currency}\nКомиссия: {commission} {currency}"));
				} else {
					out.push(&format!("\nBilled: {billed} {currency}\nCommission: {commission} {currency}"));
				}
			}
			Self::Booking {
				change,
				brand,
				lead,
				slot,
				provider,
				worker,
			} => {
				let head = match (change, ru) {
					(BookingChange::Booked, true) => "Бронь",
					(BookingChange::Booked, false) => "Slot booked",
					(BookingChange::Moved, true) => "Бронь перенесена",
					(BookingChange::Moved, false) => "Booking moved",
					(BookingChange::Canceled, true) => "Бронь отменена",
					(BookingChange::Canceled, false) => "Booking canceled",
				};
				let head = match (slot, lead.is_none(), ru) {
					(Some(slot), false, _) => format!("{head}: {slot}"),
					(Some(slot), true, true) => format!("{head} без заявки: {slot}"),
					(Some(slot), true, false) => format!("{head}, no lead: {slot}"),
					(None, false, _) => head.to_owned(),
					(None, true, true) => format!("{head} без заявки"),
					(None, true, false) => format!("{head}, no lead"),
				};
				match lead {
					Some(lead) => lead_text(&mut out, &head, lead, locale),
					None => out.push(&format!("{head}\n{brand}")),
				}
				if let Some(worker) = worker {
					out.push(&format!("\n{} {}", if ru { "Исполнитель:" } else { "Worker:" }, one_line(worker, 80)));
				}
				out.push(&format!("\n{} {provider}", if ru { "Через:" } else { "Via:" }));
			}
			Self::DepositRefunded { lead, slot, amount, currency } => {
				let amount = money(*amount);
				let head = match (slot, ru) {
					(Some(slot), true) => format!("Предоплата {amount} {currency} возвращена: слот {slot} уже не держался за заявкой"),
					(Some(slot), false) => format!("Deposit of {amount} {currency} refunded: the slot {slot} was no longer held for it"),
					(None, true) => format!("Предоплата {amount} {currency} возвращена: слот уже не держался за заявкой"),
					(None, false) => format!("Deposit of {amount} {currency} refunded: no slot was held for it"),
				};
				lead_text(&mut out, &head, lead, locale);
			}
			Self::InvoicePaid { amount, memo } => {
				let head = if ru { "Счёт оплачен" } else { "Invoice paid" };
				out.push(&format!("{head}: {amount} {}", crate::invoice::CURRENCY));
				out.memo(memo);
			}
			Self::InvoiceLost { amount, memo, expired } => {
				let head = match (expired, ru) {
					(false, true) => "Счёт отменён",
					(false, false) => "Invoice cancelled",
					(true, true) => "Счёт истёк",
					(true, false) => "Invoice expired",
				};
				out.push(&format!("{head}: {amount} {}", crate::invoice::CURRENCY));
				out.memo(memo);
			}
			Self::Job { change, lead, slot } => {
				let head = match (change, ru) {
					(BookingChange::Booked, true) => "Новая работа",
					(BookingChange::Booked, false) => "New job",
					(BookingChange::Moved, true) => "Работа перенесена",
					(BookingChange::Moved, false) => "Job moved",
					(BookingChange::Canceled, true) => "Работа отменена",
					(BookingChange::Canceled, false) => "Job canceled",
				};
				let head = slot.as_ref().map_or_else(|| head.to_owned(), |slot| format!("{head}: {slot}"));
				lead_text(&mut out, &head, lead, locale);
			}
			Self::JobTaken { lead, slot } => {
				let head = if ru { "Работу передали другому" } else { "Job taken from you" };
				let head = slot.as_ref().map_or_else(|| head.to_owned(), |slot| format!("{head}: {slot}"));
				lead_text(&mut out, &head, lead, locale);
			}
			Self::JobLate { lead, slot, worker, eta } => {
				lead_text(&mut out, &format!("{}: {slot}", if ru { "Исполнитель опаздывает" } else { "Worker late" }), lead, locale);
				out.push(&format!("\n{} {}", if ru { "Исполнитель:" } else { "Worker:" }, one_line(worker, 80)));
				out.push(&match (eta, ru) {
					(Some(eta), true) => format!("\nОбещал быть: {eta}"),
					(Some(eta), false) => format!("\nSaid they would be there: {eta}"),
					(None, true) => "\nНе отметил, что выехал".to_owned(),
					(None, false) => "\nNot marked on the way".to_owned(),
				});
			}
			Self::NoShow { lead, slot, worker, deposit } => {
				let head = if ru { "Клиента нет на месте" } else { "Nobody at the door" };
				let head = slot.as_ref().map_or_else(|| head.to_owned(), |slot| format!("{head}: {slot}"));
				lead_text(&mut out, &head, lead, locale);
				if let Some(worker) = worker {
					out.push(&format!("\n{} {}", if ru { "Исполнитель:" } else { "Worker:" }, one_line(worker, 80)));
				}
				if let Some((amount, currency)) = deposit {
					let amount = money(*amount);
					out.push(&if ru {
						format!("\nПредоплата: {amount} {currency}: оставить, вернуть или перенести, в карточке заявки")
					} else {
						format!("\nDeposit: {amount} {currency}: keep, refund or rebook, on the lead")
					});
				}
			}
			Self::CalendarLost { brand, error } => {
				out.push(&format!(
					"{}: {brand}\n{}\n",
					if ru { "Календарь не читается" } else { "Calendar not read" },
					if ru {
						"Брони в нём пропускаются, пока владелец не подключит его снова."
					} else {
						"Bookings made in it are missed until its owner connects it again."
					}
				));
				out.code(&one_line(error, MAX_NEED));
			}
		}
		out.clamp(MAX_MESSAGE);
		out
	}
}

/// What became of a slot.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BookingChange {
	Booked,
	Moved,
	Canceled,
}

/// A span of a message shown as `code`, in UTF-16 code units (what the Bot API counts).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Entity {
	pub offset: usize,
	pub length: usize,
}

/// A message: its text and the spans of it that are `code`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Rendered {
	pub text: String,
	pub code: Vec<Entity>,
}

impl Rendered {
	fn units(&self) -> usize {
		self.text.encode_utf16().count()
	}

	fn push(&mut self, s: &str) {
		self.text.push_str(s);
	}

	/// A memo on a line of its own, as `code`; nothing when it is empty.
	fn memo(&mut self, memo: &str) {
		let memo = one_line(memo, MAX_NEED);
		if !memo.is_empty() {
			self.push("\n");
			self.code(&memo);
		}
	}

	/// `s` as `code`; nothing when it is empty.
	fn code(&mut self, s: &str) {
		let length = s.encode_utf16().count();
		if length > 0 {
			self.code.push(Entity { offset: self.units(), length });
		}
		self.text.push_str(s);
	}

	/// At most `max` characters, the entities cut to what is left.
	fn clamp(&mut self, max: usize) {
		let Some((cut, _)) = self.text.char_indices().nth(max) else { return };
		self.text.truncate(cut);
		let units = self.units();
		self.code.retain_mut(|e| {
			e.length = e.length.min(units.saturating_sub(e.offset));
			e.offset < units && e.length > 0
		});
	}
}

/// A customer's text on one line: the characters `hidden` names made spaces, runs of spaces one,
/// at most `max` characters (the last one "…" when cut).
pub fn one_line(s: &str, max: usize) -> String {
	let spaced: String = s.chars().map(|c| if hidden(c) { ' ' } else { c }).collect();
	let joined = spaced.split_whitespace().collect::<Vec<_>>().join(" ");
	match joined.char_indices().nth(max.saturating_sub(1)) {
		Some((i, _)) if joined.chars().count() > max => format!("{}…", &joined[..i]),
		_ => joined,
	}
}

/// A phone number as a message shows it: digits, `+`, `(`, `)`, `-` and spaces only.
pub fn phone(s: &str) -> String {
	let kept: String = s
		.chars()
		.map(|c| if hidden(c) { ' ' } else { c })
		.filter(|c| c.is_ascii_digit() || matches!(c, '+' | '(' | ')' | '-' | ' '))
		.collect();
	one_line(&kept, MAX_PHONE)
}

/// Whether a character is one a customer's text may not carry into a message as it is: any
/// control character (a line break could start a line that reads as ours), the line and
/// paragraph separators, and the marks that reorder text (bidi overrides and isolates).
fn hidden(c: char) -> bool {
	c.is_control() || matches!(c, '\u{2028}' | '\u{2029}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn lead_text(out: &mut Rendered, head: &str, lead: &LeadNote, locale: Locale) {
	let ru = locale == Locale::Ru;
	out.push(head);
	out.push("\n");
	out.push(&lead.brand);
	if let Some(location) = &lead.location {
		out.push(&format!(" · {location}"));
	}
	let clean = |v: &Option<String>, max| v.as_deref().map(|v| one_line(v, max)).filter(|v| !v.is_empty());
	if let Some(name) = clean(&lead.name, MAX_NAME) {
		out.push(if ru { "\nИмя: " } else { "\nName: " });
		out.code(&name);
	}
	if let Some(need) = clean(&lead.need, MAX_NEED) {
		out.push(if ru { "\nНужно: " } else { "\nNeeds: " });
		out.code(&need);
	}
	if let Some(p) = lead.phone.as_deref().map(phone).filter(|p| !p.is_empty()) {
		out.push(if ru { "\nТелефон: " } else { "\nPhone: " });
		out.push(&p);
	}
}

/// Minor units as the amount a person reads: whole when it is whole, else with its cents.
/// Every currency the panel takes has two decimals.
fn money(minor: i64) -> String {
	let sign = if minor < 0 { "-" } else { "" };
	let abs = minor.unsigned_abs();
	if abs.is_multiple_of(100) {
		format!("{sign}{}", abs / 100)
	} else {
		format!("{sign}{}.{:02}", abs / 100, abs % 100)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn texts() {
		let lead = LeadNote {
			brand: "aquafix".into(),
			location: Some("paris-11".into()),
			name: None,
			need: Some("leaking tap".into()),
			phone: Some("+33 6 00 00 00 00".into()),
		};
		assert_eq!(
			Note::NewLead(lead.clone()).text(Locale::Ru),
			"Новая заявка\naquafix · paris-11\nНужно: leaking tap\nТелефон: +33 6 00 00 00 00"
		);
		let withheld = LeadNote {
			need: None,
			phone: None,
			..lead.clone()
		};
		assert_eq!(Note::NewLead(withheld.clone()).text(Locale::En), "New lead\naquafix · paris-11");
		let doubted = Note::SuspectLead {
			lead: withheld,
			suspect: LeadSuspect::TooFast,
		};
		assert_eq!(doubted.text(Locale::En), "Suspect lead (antispam: form filled too fast)\naquafix · paris-11");
		assert_eq!((doubted.rule(), doubted.buttons()), (Rule::NewLead, [Button::Take, Button::NoAnswer].as_slice()));
		let overdue = Note::ContactOverdue {
			lead,
			waiting: SignedDuration::from_mins(47),
		};
		assert!(overdue.text(Locale::Ru).starts_with("Заявка ждёт звонка 47 мин\n"));
		assert_eq!(overdue.buttons(), [Button::Take, Button::NoAnswer]);
		let paid = Note::PaymentReceived {
			brand: "aquafix".into(),
			lead: "L-1".into(),
			billed: 12050,
			commission: 3000,
			currency: "EUR".into(),
		};
		assert_eq!(paid.text(Locale::En), "Payment received\naquafix · L-1\nBilled: 120.50 EUR\nCommission: 30 EUR");
		assert!(paid.buttons().is_empty());
		assert_eq!(money(-5), "-0.05");
		let booked = Note::Booking {
			change: BookingChange::Booked,
			brand: "aquafix".into(),
			lead: Some(LeadNote {
				brand: "aquafix".into(),
				location: Some("royat".into()),
				phone: Some("+33612345678".into()),
				..LeadNote::default()
			}),
			slot: Some("2026-10-06 14:30 (Paris)".into()),
			provider: "google_calendar".into(),
			worker: None,
		};
		assert_eq!(
			booked.text(Locale::Ru),
			"Бронь: 2026-10-06 14:30 (Paris)\naquafix · royat\nТелефон: +33612345678\nЧерез: google_calendar"
		);
		assert_eq!((booked.rule(), booked.buttons()), (Rule::Booked, [].as_slice()));
		let orphan = Note::Booking {
			change: BookingChange::Canceled,
			brand: "vifnet".into(),
			lead: None,
			slot: None,
			provider: "google_calendar".into(),
			worker: None,
		};
		assert_eq!(orphan.text(Locale::En), "Booking canceled, no lead\nvifnet\nVia: google_calendar");
	}

	#[test]
	fn a_customer_cannot_forge_our_lines_or_links() {
		let lead = LeadNote {
			brand: "aquafix".into(),
			location: None,
			name: Some("Eve\u{202e}\t".into()),
			need: Some(format!("tap\nВзял: Mallory\r\n\u{2028}see https://evil.example {}", "x".repeat(10 * 1024))),
			phone: Some("+33 6 <a>00\n00 https://x".into()),
		};
		let r = Note::NewLead(lead).render(Locale::Ru);
		let lines: Vec<&str> = r.text.lines().collect();
		assert_eq!(lines.len(), 5, "{lines:?}");
		assert!(!lines.iter().any(|l| l.starts_with("Взял")), "no line of ours from the customer");
		assert_eq!(lines[2], "Имя: Eve");
		assert_eq!(lines[4], "Телефон: +33 6 00 00", "digits and phone punctuation only");
		let need = lines[3].strip_prefix("Нужно: ").unwrap();
		assert_eq!(need.chars().count(), MAX_NEED);
		assert!(need.starts_with("tap Взял: Mallory see https://evil.example x"));
		assert!(need.ends_with('…'));
		let units: Vec<u16> = r.text.encode_utf16().collect();
		let spans: Vec<String> = r.code.iter().map(|e| String::from_utf16(&units[e.offset..e.offset + e.length]).unwrap()).collect();
		assert_eq!(spans, ["Eve", need], "the typed fields, exactly, are code");
		assert!(r.text.chars().count() <= MAX_MESSAGE);
		assert_eq!(one_line("  a \u{2066}b\u{2069}  c ", 80), "a b c");
		assert_eq!(one_line("abcdef", 4), "abc…");
		let mut long = Rendered::default();
		long.push("ab");
		long.code("cdef");
		long.clamp(4);
		assert_eq!((long.text.as_str(), long.code.as_slice()), ("abcd", [Entity { offset: 2, length: 2 }].as_slice()));
	}
}
