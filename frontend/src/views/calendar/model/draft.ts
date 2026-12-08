import type { Calendar, CalendarSettings } from "@/entities/calendar";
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
  };
}

export const EMPTY_DRAFT: CalendarDraft = { brand: "", name: "", time_zone: "", places: [], duration: "", step: "", buffer: "", notice: "", horizon: "", deposit: null };

const whole = (s: string) => (/^\d+$/.test(s.trim()) ? Number(s.trim()) : null);

/** The wire's calendar, or null while a number does not parse (the server judges the ranges). */
export function bodyOf(d: CalendarDraft): { name: string; time_zone: string; places: string[]; settings: CalendarSettings } | null {
  const n = [d.duration, d.step, d.buffer, d.notice, d.horizon].map(whole);
  const [duration, step, buffer, notice, horizon] = n;
  if (duration == null || step == null || buffer == null || notice == null || horizon == null) return null;
  const cents = d.deposit === null ? null : parseMoney(d.deposit.amount);
  if (d.deposit !== null && cents === null) return null;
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
    },
  };
}
