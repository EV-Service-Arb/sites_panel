import { BOOKING_REJECTIONS, type BookingRejection } from "./generated/booking-rejections.js";
import { CALENDAR_LIMITS as LIMIT } from "./generated/calendar-limits.js";
import type { Prepay, SlotDay, Slots } from "./generated/types.js";
import { isDate, isObject } from "./text.js";

const HH_MM = /^([01]\d|2[0-3]):[0-5]\d$/;
const HOUR_MS = 3_600_000;

const exactly = (v: Record<string, unknown>, keys: readonly string[]) => Object.keys(v).length === keys.length && keys.every(k => Object.hasOwn(v, k));

const isZone = (tz: string): boolean => {
  try {
    new Intl.DateTimeFormat("en-US", { timeZone: tz });
    return true;
  } catch {
    // Intl refuses a zone it does not know: that is the answer.
    return false;
  }
};

function prepayOf(v: unknown): Prepay | null | undefined {
  if (v === null) return null;
  if (!isObject(v) || !exactly(v, ["amount_cents", "currency"])) return undefined;
  const { amount_cents, currency } = v;
  if (typeof amount_cents !== "number" || !Number.isSafeInteger(amount_cents) || amount_cents < 1 || amount_cents > LIMIT.maxPrepayCents) return undefined;
  if (typeof currency !== "string" || !/^[A-Z]{3}$/.test(currency)) return undefined;
  return { amount_cents, currency };
}

function dayOf(v: unknown): SlotDay | null {
  if (!isObject(v) || !exactly(v, ["date", "starts"]) || !isDate(v.date) || !Array.isArray(v.starts)) return null;
  const starts: string[] = [];
  for (const s of v.starts as unknown[]) {
    // HH:MM sorts as the time it names: each after the one before.
    if (typeof s !== "string" || !HH_MM.test(s) || (starts.length > 0 && s <= (starts.at(-1) ?? ""))) return null;
    starts.push(s);
  }
  return { date: v.date, starts };
}

/**
 * `GET /api/internal/brands/{brand}/locations/{slug}/slots`'s answer, or `null`: the place is in no
 * calendar (`{}`), or the answer is not one the contract takes — either way, no slot to offer.
 * `starts` are `HH:MM` in `time_zone`; `startAtOf` makes the instant `booking.requested` sends.
 */
export function slotsOf(v: unknown): Slots | null {
  if (!isObject(v)) return null;
  // `covered` only where the read named a postal code; a panel before it never says it.
  const covered = v.covered;
  if (!exactly(v, covered === undefined ? ["time_zone", "duration_minutes", "prepay", "days"] : ["time_zone", "duration_minutes", "prepay", "days", "covered"])) return null;
  if (covered !== undefined && typeof covered !== "boolean") return null;
  const { time_zone, duration_minutes, days } = v;
  if (typeof time_zone !== "string" || !isZone(time_zone)) return null;
  if (typeof duration_minutes !== "number" || !Number.isSafeInteger(duration_minutes) || duration_minutes < LIMIT.minMinutes || duration_minutes > LIMIT.maxDurationMinutes) return null;
  const prepay = prepayOf(v.prepay);
  if (prepay === undefined || !Array.isArray(days) || days.length > LIMIT.maxSlotDays) return null;
  const read = (days as unknown[]).map(dayOf);
  if (read.some(d => d === null)) return null;
  return covered === undefined ? { time_zone, duration_minutes, prepay, days: read as SlotDay[] } : { time_zone, duration_minutes, prepay, days: read as SlotDay[], covered };
}

/**
 * The read of a place's free starts: `days` (1–31) local days from `from` (`YYYY-MM-DD`); with a
 * `postalCode` (`postalCodeOf`), only those a worker covering it is free at, and `covered` says
 * whether anyone does.
 */
export const slotsPath = (brand: string, slug: string, from: string, days: number, postalCode?: string): string =>
  `/api/internal/brands/${encodeURIComponent(brand)}/locations/${encodeURIComponent(slug)}/slots?from=${from}&days=${days}${postalCode === undefined ? "" : `&postal_code=${encodeURIComponent(postalCode)}`}`;

/** How far ahead of UTC `tz`'s clocks are at `ms`, in ms. */
function offsetAt(tz: string, ms: number): number {
  const parts = new Intl.DateTimeFormat("en-US", { timeZone: tz, hourCycle: "h23", year: "numeric", month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit", second: "2-digit" }).formatToParts(new Date(ms));
  const n = (t: Intl.DateTimeFormatPartTypes) => Number(parts.find(p => p.type === t)?.value);
  return Date.UTC(n("year"), n("month") - 1, n("day"), n("hour"), n("minute"), n("second")) - Math.floor(ms / 1000) * 1000;
}

/**
 * The instant of `time` (`HH:MM`) on `date` in `tz`, RFC 3339 in UTC, as `booking.requested`'s
 * `start_at`: `null` for a time the clocks skip (or not `HH:MM`, or not a day); the earlier of a
 * time they repeat. `panel_core::calendar::start_at` reads the same (`contracts/vectors/booking/start-at.json`).
 */
export function startAtOf(tz: string, date: string, time: string): string | null {
  if (!isDate(date) || !HH_MM.test(time) || !isZone(tz)) return null;
  const [y = 0, m = 0, d = 0] = date.split("-").map(Number);
  const [hh = 0, mm = 0] = time.split(":").map(Number);
  const wall = Date.UTC(y, m - 1, d, hh, mm);
  const fits = [-24, 0, 24]
    .map(h => wall - offsetAt(tz, wall + h * HOUR_MS))
    .filter(t => t + offsetAt(tz, t) === wall)
    .sort((a, b) => a - b);
  const first = fits[0];
  return first === undefined ? null : new Date(first).toISOString().replace(".000Z", "Z");
}

/** Why the panel refused a `native` `booking.requested`, from its verdict's reason (`slot_taken: …`): a page offers another slot on `slot_taken`. */
export function bookingRejection(reason: string): BookingRejection | null {
  const i = reason.indexOf(": ");
  const word = i < 0 ? null : reason.slice(0, i);
  return BOOKING_REJECTIONS.find(r => r === word) ?? null;
}
