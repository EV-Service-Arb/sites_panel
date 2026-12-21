import type { OpeningHours } from "@evinvest/sites-contract";

import type { TimeOff } from "@/shared/api/schema";
import { minutesOf } from "@/shared/lib/clock";

import { wallOf, weekdayOf } from "./zone";

const DAY = 24 * 60;

/** Minutes of a local day, `[from, to)`. */
export type Span = readonly [number, number];

/** The spans a week's rows give a local day. */
export function hoursOn(hours: readonly OpeningHours[], date: string): Span[] {
  const day = weekdayOf(date);
  return hours.flatMap((h) => {
    const opens = minutesOf(h.opens);
    const closes = minutesOf(h.closes);
    if (opens === null || closes === null) throw new Error(`${h.opens}–${h.closes}: hours the panel checked`);
    return h.days.includes(day) ? [[opens, closes] as const] : [];
  });
}

/** The part of a local day time off covers. */
export function offOn(timeOff: readonly TimeOff[], tz: string, date: string): Span[] {
  return timeOff.flatMap((o) => {
    const f = wallOf(o.from, tz);
    const u = wallOf(o.to, tz);
    const span = [f.date < date ? 0 : f.minutes, u.date > date ? DAY : u.minutes] as const;
    return f.date <= date && u.date >= date && span[1] > span[0] ? [span] : [];
  });
}

/** What of `[lo, hi)` none of `spans` covers. */
export function gaps(spans: readonly Span[], lo: number, hi: number): Span[] {
  const out: Span[] = [];
  let at = lo;
  for (const [from, to] of [...spans].sort((a, b) => a[0] - b[0])) {
    if (from > at) out.push([at, Math.min(from, hi)]);
    at = Math.max(at, to);
  }
  if (at < hi) out.push([at, hi]);
  return out.filter(([a, b]) => b > a);
}

