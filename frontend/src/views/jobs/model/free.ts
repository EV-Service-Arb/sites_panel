import { type Span, gaps, hoursOn, offOn, wallOf } from "@/entities/calendar";
import type { OwnCalendar } from "@/shared/api/schema";

import type { Slotted } from "./job";

const DAY = 24 * 60;

/** A job's minutes on a local day of `tz`; one without an end blocks only its start (a provider's booking may say none). */
function spanOn(j: Slotted, tz: string, date: string): Span[] {
  const s = wallOf(j.start, tz);
  const e = wallOf(j.booking.end_at ?? j.start, tz);
  if (s.date > date || e.date < date) return [];
  return [[s.date < date ? 0 : s.minutes, e.date > date ? DAY : e.minutes]];
}

/** When a worker is free on a local day of a calendar of theirs: their hours there, less their time off there and every job of theirs. */
export function freeOn(c: OwnCalendar, date: string, jobs: readonly Slotted[]): Span[] {
  if (!c.active) return [];
  const busy = jobs.filter((j) => j.booking.status !== "canceled").flatMap((j) => spanOn(j, c.time_zone, date));
  const off = offOn(c.time_off, c.time_zone, date);
  return hoursOn(c.hours, date).flatMap(([from, to]) => gaps([...off, ...busy], from, to));
}
