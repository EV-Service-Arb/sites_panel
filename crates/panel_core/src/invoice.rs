//! An invoice the panel issues through banking's ScopeLedger (`scope.v1.InvoiceService`, the
//! protos in `contracts/proto/scope`): the state the panel stores, and the checks on what an
//! operator types before anything reaches banking.
//!
//! Banking is the authority on an invoice: its id, its pay page, whether it was paid. The panel
//! keeps a row per invoice it asked for, so a retry finds the first attempt and the list needs
//! no call to banking.

use std::sync::LazyLock;

use regex::Regex;
use uuid::Uuid;

use crate::Invalid;

/// The concierge tenant (banking scope) the panel's invoices live in.
pub const SCOPE: &str = "sa";
/// The scope account every invoice pays into. Its prefix `sa:` is the panel's grant in
/// banking's grants file (`(client sa, scope sa, prefix sa:)`).
pub const ACCOUNT_LABEL: &str = "sa:invoices";
/// The type half of the `subject_ref` banking echoes in the invoice and its money events:
/// `sa_invoice:<the panel's row id>`.
pub const SUBJECT_REF_TYPE: &str = "sa_invoice";
/// What banking's amounts are in.
pub const CURRENCY: &str = "USDT";
/// Banking refuses a longer memo (`validate_memo`, counted in characters).
pub const MAX_MEMO_CHARS: usize = 140;
/// Banking refuses an `expires_at` further ahead than this.
pub const MAX_EXPIRES_IN_DAYS: u32 = 30;
/// Banking's canonical decimal, within the panel's own bound on an amount typed by hand: whole USDT
/// up to 999 999 999 without a leading zero, at most 6 decimals (a micro-USDT; banking would take
/// 18) without a trailing zero, never zero. ECMAScript's and Rust's alike.
pub const AMOUNT_PATTERN: &str = r"^([1-9][0-9]{0,8}(\.[0-9]{0,5}[1-9])?|0\.[0-9]{0,5}[1-9])$";
/// A memo is one line: no control character (U+0000–U+001F, U+007F–U+009F). ECMAScript's and Rust's alike.
pub const MEMO_PATTERN: &str = r"^[^\x00-\x1F\x7F-\x9F]*$";

static AMOUNT: LazyLock<Regex> = LazyLock::new(|| Regex::new(AMOUNT_PATTERN).expect("a constant"));
static MEMO: LazyLock<Regex> = LazyLock::new(|| Regex::new(MEMO_PATTERN).expect("a constant"));

vocabulary! {
	/// Where an invoice stands, as the panel stores it.
	pub enum InvoiceState, "invoice state is not one of creating, open, processing, paid, cancelled, expired" {
		/// The panel has the row, banking has not answered yet (or the answer was lost): a retry
		/// with the same idempotency key sends the stored terms again.
		Creating => "creating",
		/// Payable on banking's pay page.
		Open => "open",
		/// The payer paid and the ledger has not posted it yet. Not a payment: it ends `paid`, or
		/// falls back to `open` if the ledger refuses it. Never fulfil on it.
		Processing => "processing",
		/// The ledger took the payment (`INVOICE_STATE_PAID`, `KIND_INVOICE_PAID`). Final.
		Paid => "paid",
		Cancelled => "cancelled",
		Expired => "expired",
	}
}

impl InvoiceState {
	/// Nothing banking says later moves an invoice out of these.
	pub fn is_final(self) -> bool {
		match self {
			Self::Paid | Self::Cancelled | Self::Expired => true,
			Self::Creating | Self::Open | Self::Processing => false,
		}
	}

	/// The state to store when banking reports `reported` for an invoice stored as `self`. A
	/// paid invoice stays paid, whatever comes after: banking never takes a payment back, and
	/// an answer that seems to is a stale read, not news.
	pub fn after(self, reported: Self) -> Self {
		if self == Self::Paid { self } else { reported }
	}
}

/// The idempotency key of opening [`ACCOUNT_LABEL`]: one for good, as the account is.
pub const OPEN_ACCOUNT_KEY: &str = "sa-panel:open-account:sa:invoices";

/// An amount as [`AMOUNT_PATTERN`] has it, canonical already: `12.50` is refused, not read as `12.5`.
pub fn check_amount(amount: &str) -> Result<(), Invalid> {
	if AMOUNT.is_match(amount) {
		Ok(())
	} else {
		Err(Invalid::new(format!(
			"amount is a positive {CURRENCY} amount in canonical form like 12.5 (no leading or trailing zeros), at most 9 digits before the point and 6 after"
		)))
	}
}

/// The memo the payer reads: at most [`MAX_MEMO_CHARS`] characters, [`MEMO_PATTERN`]'s. Banking
/// checks it again, and also refuses a link in it.
pub fn check_memo(memo: &str) -> Result<(), Invalid> {
	if memo.chars().count() > MAX_MEMO_CHARS {
		return Err(Invalid::new(format!("memo is longer than {MAX_MEMO_CHARS} characters")));
	}
	if !MEMO.is_match(memo) {
		return Err(Invalid::new("memo is plain text on one line, without control characters"));
	}
	Ok(())
}

/// Days until the invoice lapses: 1 to [`MAX_EXPIRES_IN_DAYS`].
pub fn check_expires_in_days(days: u32) -> Result<(), Invalid> {
	if (1..=MAX_EXPIRES_IN_DAYS).contains(&days) {
		Ok(())
	} else {
		Err(Invalid::new(format!("expires_in_days is 1 to {MAX_EXPIRES_IN_DAYS}")))
	}
}

/// `sa_invoice:<id>`, the form banking requires (a type, a colon, a lowercase hyphenated UUID).
pub fn subject_ref(id: Uuid) -> String {
	format!("{SUBJECT_REF_TYPE}:{}", id.hyphenated())
}

/// The idempotency key banking gets for the invoice the panel's row `id` stands for: one per
/// row, so a retry of the same panel request is a repeat at banking too.
pub fn ledger_key(id: Uuid) -> String {
	format!("sa-panel:invoice:{}", id.hyphenated())
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn only_canonical_amounts_pass() {
		for ok in ["12.5", "12.05", "1000", "0.5", "0.000001", "999999999.999999"] {
			assert!(check_amount(ok).is_ok(), "{ok}");
		}
		for bad in [
			"", ".", "0", "0.0", "00", "12.50", "0012.05", "1000.", ".5", " 7 ", "-1", "+1", "1e3", "1,5", "1.2.3", "0.0000001", "1000000000", "١٢", "1 000", "NaN",
		] {
			assert!(check_amount(bad).is_err(), "{bad:?} is refused");
		}
	}

	#[test]
	fn memos_are_bounded_plain_text() {
		assert!(check_memo("").is_ok());
		assert!(check_memo(&"я".repeat(MAX_MEMO_CHARS)).is_ok(), "counted in characters, not bytes");
		assert!(check_memo(&"я".repeat(MAX_MEMO_CHARS + 1)).is_err());
		for control in ["two\nlines", "\0", "tab\t", "del\u{7f}", "c1\u{9f}"] {
			assert!(check_memo(control).is_err(), "{control:?}");
		}
		assert!(check_memo("\u{a0}non-breaking, ok").is_ok());
	}

	#[test]
	fn expiry_is_one_to_thirty_days() {
		assert!(check_expires_in_days(0).is_err());
		assert!(check_expires_in_days(1).is_ok());
		assert!(check_expires_in_days(30).is_ok());
		assert!(check_expires_in_days(31).is_err());
	}

	#[test]
	fn states_round_trip_and_paid_is_never_left() {
		for s in InvoiceState::ALL {
			assert_eq!(InvoiceState::parse(s.as_str()), Ok(s));
		}
		assert!(InvoiceState::parse("PAID").is_err());
		for s in InvoiceState::ALL {
			assert_eq!(InvoiceState::Paid.after(s), InvoiceState::Paid, "{s:?}");
		}
		assert_eq!(InvoiceState::Open.after(InvoiceState::Processing), InvoiceState::Processing);
		assert_eq!(InvoiceState::Processing.after(InvoiceState::Open), InvoiceState::Open, "a refused payment falls back to open");
	}

	#[test]
	fn the_subject_ref_has_banking_s_shape() {
		let id = Uuid::parse_str("0192F0C1-7B3A-7C2E-9D4F-1A2B3C4D5E6F").unwrap();
		assert_eq!(subject_ref(id), "sa_invoice:0192f0c1-7b3a-7c2e-9d4f-1a2b3c4d5e6f");
		assert_eq!(ledger_key(id), "sa-panel:invoice:0192f0c1-7b3a-7c2e-9d4f-1a2b3c4d5e6f");
	}
}
