import { PRICING_CURRENCY } from "@evinvest/sites-contract";

import { type Job, hhmm, wallOf } from "@/entities/calendar";
import { contactOf, fieldsOf, quotedPrice } from "@/entities/lead";
import type { BookingStatus, Step } from "@/shared/api/schema";

export const keyOf = (j: Job) => `${j.brand}/${j.lead_id}`;

/** A job with its start, on its calendar's clock: `/jobs` answers slots only. */
export type Slotted = Job & { start: string; tz: string; day: string };

export function slotted(j: Job): Slotted {
  if (j.booking.start_at === null) throw new Error(`${keyOf(j)}: a job without a slot`);
  const tz = j.time_zone ?? "UTC"; // its place left every calendar: its clock is said as UTC
  return { ...j, start: j.booking.start_at, tz, day: wallOf(j.booking.start_at, tz).date };
}

/** "10:00", on the job's calendar's clock; "10:00 UTC" for a job in no calendar any more. */
export const clock = (j: Slotted, at: string | number) => `${hhmm(wallOf(at, j.tz).minutes)}${j.time_zone === null ? " UTC" : ""}`;

export const span = (j: Slotted) => (j.booking.end_at === null ? clock(j, j.start) : `${clock(j, j.start)}–${clock(j, j.booking.end_at)}`);

export type Stage = BookingStatus | Step | "paid";

export function stageOf(j: Job): Stage {
  const b = j.booking;
  if (b.status === "booked") return b.progress?.step ?? "booked";
  if (b.status === "done") return j.payments.length > 0 ? "paid" : "done";
  return b.status;
}

export const isClosed = (s: Stage) => s === "done" || s === "paid" || s === "no_show";

export const STEPS = ["on_the_way", "on_site", "done", "paid"] as const;

export const textOf = (job: Job, key: string): string | null => {
  const v = fieldsOf(job.customer ?? undefined)[key];
  return typeof v === "string" && v.trim() !== "" ? v : null;
};

export const firstName = (name: string | null): string | null => name?.trim().split(/\s+/)[0] ?? null;

export const customerOf = (j: Job) => contactOf(j.customer ?? undefined);

export const mapsUrl = (address: string) => `https://www.google.com/maps/dir/?api=1&destination=${encodeURIComponent(address)}`;

export interface Money {
  cents: number;
  currency: string;
}

/** What is left to take on site: the quote less the deposit; null without a quote, or a deposit in another currency than the quote's. */
export function collectOf(j: Job): Money | null {
  const quoted = quotedPrice(j);
  const deposit = j.booking.deposit;
  if (quoted === null) return null;
  if (deposit === null) return { cents: quoted, currency: PRICING_CURRENCY };
  return deposit.currency === PRICING_CURRENCY ? { cents: quoted - deposit.amount_cents, currency: PRICING_CURRENCY } : null;
}

/** Sums of one currency; null when they are in several. */
export function totalOf(parts: readonly Money[]): Money | null {
  const [first] = parts;
  if (first === undefined || parts.some((p) => p.currency !== first.currency)) return null;
  return { cents: parts.reduce((s, p) => s + p.cents, 0), currency: first.currency };
}

export const depositOf = (j: Job): Money | null => (j.booking.deposit === null ? null : { cents: j.booking.deposit.amount_cents, currency: j.booking.deposit.currency });

export const paymentsOf = (j: Job): Money[] => j.payments.map((p) => ({ cents: p.billed, currency: p.currency }));

export function paidOf(j: Job): Money | null {
  const deposit = depositOf(j);
  return totalOf([...(deposit === null ? [] : [deposit]), ...paymentsOf(j)]);
}
