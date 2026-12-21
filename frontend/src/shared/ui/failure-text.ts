import type { Failure } from "@/shared/api";
import type { T } from "@/shared/i18n";

/** What to tell a person about a failed call: our words where theirs would mean nothing to them, else the service's. */
export function failureText(failure: Failure, t: T): string {
  switch (failure.code) {
    case "network":
      return t("state.network");
    case "csrf":
      return t("state.csrf");
    case "unauthenticated":
    case "forbidden":
      return t("state.forbidden");
    case "unavailable":
    case "bad_gateway":
    case "invoices_unavailable":
    case "ledger_unavailable":
    case "google_unavailable":
    case "not_granted":
      return t("state.unavailable.body");
    case "internal":
      return t("state.error", { detail: failure.code });
    case "routing_currency_in_use":
      return t("cal.routingCurrencyInUse");
    case "photo_required":
    case "not_arrived":
    case "arrived":
    case "photo_limit":
    case "not_done":
    case "commission_unsaid":
      return t(`jobs.refused.${failure.code}`);
    case "already_attached":
    case "already_decided":
    case "gone":
    case "no_deposit":
    case "not_held":
    case "not_no_show":
    case "bad_request":
    case "booking_done":
    case "consent_expired":
    case "email_taken":
    case "gmb_taken":
    case "google_refused":
    case "idempotency_conflict":
    case "idempotency_key_taken":
    case "invalid_calendar":
    case "invalid_pricing":
    case "invalid_settings":
    case "invoice_not_open":
    case "invoice_processing":
    case "ledger_refused":
    case "native_without_calendar":
    case "no_booking":
    case "no_calendar":
    case "no_won_job":
    case "not_booked":
    case "not_found":
    case "payments_unavailable":
    case "place_exists":
    case "place_taken":
    case "scope_frozen":
    case "stale":
    case "too_large":
    case "worker_busy":
    case "worker_unavailable":
      return failure.error;
    default:
      return failure satisfies never;
  }
}
