import type { Calendar, CalendarSettings, CalendarWorker } from "@/entities/calendar";
import { type Currency, currencyValues } from "@/shared/api/schema";
import { parseMoney } from "@/shared/lib/format";

/** A calendar as typed: numbers stay text until they parse; every field is said, none has a default. */
export interface CalendarDraft {
  brand: string;
  name: string;
  time_zone: string;
  places: string[];
  duration: string;
  step: string;
  buffer: string;
  notice: string;
  horizon: string;
  deposit: { amount: string; currency: Currency } | null;
  /** Routing: the random share in percent, the record's window and maturity in days, the prior's weight in assignments. */
  explore: string;
  window: string;
  maturity: string;
  prior: string;
  /** Null until the brand's pricing or the deposit says it, or the operator does. */
  routingCurrency: Currency | null;
}

export function currencyOf(code: string): Currency {
  const c = currencyValues.find((x) => x === code);
  if (c === undefined) throw new Error(`${code} is none of the panel's currencies`);
  return c;
}

export function draftOf(c: Calendar): CalendarDraft {
  const s = c.settings;
  return {
    brand: c.brand,
    name: c.name,
    time_zone: c.time_zone,
    places: [...c.places],
    duration: String(s.duration_minutes),
    step: String(s.step_minutes),
    buffer: String(s.buffer_minutes),
    notice: String(s.notice_minutes),
    horizon: String(s.horizon_days),
    deposit: s.prepay === null ? null : { amount: String(s.prepay.amount_cents / 100), currency: currencyOf(s.prepay.currency) },
    explore: String(s.routing.explore_bp / 100),
    window: String(s.routing.window_days),
    maturity: String(s.routing.maturity_days),
    prior: String(s.routing.prior_assignments),
    routingCurrency: currencyOf(s.routing.currency),
  };
}

export const EMPTY_DRAFT: CalendarDraft = {
  brand: "",
  name: "",
  time_zone: "",
  places: [],
  duration: "",
  step: "",
  buffer: "",
  notice: "",
  horizon: "",
  deposit: null,
  explore: "",
  window: "",
  maturity: "",
  prior: "",
  routingCurrency: null,
};

/** A new calendar's routing currency: the brand's pricing's, else the deposit's; null when neither says one. */
export const routingCurrencyOf = (pricing: Currency | null, deposit: CalendarDraft["deposit"]): Currency | null => pricing ?? deposit?.currency ?? null;

type MemberRouting = Pick<CalendarWorker, "coverage" | "priority_bp">;

/** A member's coverage and priority as typed: `coverage` null until chosen, `codes` the postal codes, `priority` in percent. */
export interface RoutingDraft {
  coverage: "all" | "codes" | null;
  codes: string;
  priority: string;
}

export const NO_ROUTING: RoutingDraft = { coverage: null, codes: "", priority: "" };

export const routingDraftOf = (m: MemberRouting): RoutingDraft => ({
  coverage: m.coverage === "all" ? "all" : "codes",
  codes: m.coverage === "all" ? "" : m.coverage.join(" "),
  priority: String(m.priority_bp / 100),
});

/** The member's routing, or null until both are said and parse. */
export function memberRoutingOf(d: RoutingDraft): MemberRouting | null {
  const priority = percentBp(d.priority);
  if (priority === null || priority > 100_000 || d.coverage === null) return null;
  if (d.coverage === "all") return { coverage: "all", priority_bp: priority };
  const codes = d.codes.split(/[\s,;]+/).filter((c) => c !== "");
  return codes.length > 0 && codes.every((c) => /^\d{5}$/.test(c)) ? { coverage: codes, priority_bp: priority } : null;
}

const whole = (s: string) => (/^\d+$/.test(s.trim()) ? Number(s.trim()) : null);
const percentBp = (s: string) => (/^\d+(\.\d{1,2})?$/.test(s.trim()) ? Math.round(Number(s.trim()) * 100) : null);

/** The wire's calendar, or null while a number does not parse (the server judges the ranges). */
export function bodyOf(d: CalendarDraft): { name: string; time_zone: string; places: string[]; settings: CalendarSettings } | null {
  const n = [d.duration, d.step, d.buffer, d.notice, d.horizon].map(whole);
  const [duration, step, buffer, notice, horizon] = n;
  if (duration == null || step == null || buffer == null || notice == null || horizon == null) return null;
  const [explore, window, maturity, prior] = [percentBp(d.explore), whole(d.window), whole(d.maturity), whole(d.prior)];
  if (explore == null || window == null || maturity == null || prior == null) return null;
  const cents = d.deposit === null ? null : parseMoney(d.deposit.amount);
  if ((d.deposit !== null && cents === null) || d.routingCurrency === null) return null;
  return {
    name: d.name,
    time_zone: d.time_zone,
    places: d.places,
    settings: {
      duration_minutes: duration,
      step_minutes: step,
      buffer_minutes: buffer,
      notice_minutes: notice,
      horizon_days: horizon,
      prepay: d.deposit === null || cents === null ? null : { amount_cents: cents, currency: d.deposit.currency },
      routing: { explore_bp: explore, window_days: window, maturity_days: maturity, prior_assignments: prior, currency: d.routingCurrency },
    },
  };
}
