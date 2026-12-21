import type { Appointment, Calendar } from "@/entities/calendar";
import { instantAt } from "@/entities/calendar";

import { hoursOn, workedOn } from "./board";

/** Why a drop asks before it books: each an operator's call the API would take without a word. */
export type Ask =
  | { kind: "hours"; minutes: number }
  | { kind: "off" }
  | { kind: "buffer"; next: Appointment; gap: number }
  | { kind: "past"; minutes: number }
  | { kind: "area" };

/** A start judged for a worker (Figma D5): it fits, another job is in the way, or the operator is asked. */
export type Verdict = { kind: "fits" } | { kind: "busy"; with: Appointment } | { kind: "ask"; asks: Ask[] } | { kind: "skipped" };

/** What is placed: a waiting lead or an appointment being moved. */
export interface Placing {
  brand: string;
  lead_id: string;
  postal_code: string | null;
}

/** A start on a worker's lane: a local day and its minute. */
export interface Target {
  worker: number;
  date: string;
  minutes: number;
}

const MIN = 60_000;

/** A slot's instants as the API's busy rule reads them: what holds a worker (booked, done, no-show, a hold not lapsed). */
function holds(a: Appointment, now: number): [number, number] | null {
  const b = a.booking;
  if (b.start_at === null || b.worker_id === null) return null;
  const on = b.status === "booked" || b.status === "done" || b.status === "no_show" || (b.status === "held" && b.hold_until !== null && Date.parse(b.hold_until) > now);
  if (!on) return null;
  const s = Date.parse(b.start_at);
  return [s, b.end_at === null ? s : Date.parse(b.end_at)];
}

/** `placing` null: any lead, its area unknown — the board's own free starts. */
export function verdictOf(calendar: Calendar, appointments: readonly Appointment[], placing: Placing | null, at: Target, now: number): Verdict {
  const { duration_minutes: duration, buffer_minutes: buffer } = calendar.settings;
  const startIso = instantAt(calendar.time_zone, at.date, at.minutes);
  if (startIso === null) return { kind: "skipped" };
  const start = Date.parse(startIso);
  const end = start + duration * MIN;
  const asks: Ask[] = [];
  let near: { a: Appointment; gap: number } | null = null;
  for (const a of appointments) {
    if (a.booking.worker_id !== at.worker || (placing !== null && a.brand === placing.brand && a.lead_id === placing.lead_id)) continue;
    const h = holds(a, now);
    if (h === null) continue;
    if (h[0] < end && start < h[1]) return { kind: "busy", with: a };
    const gap = h[0] >= end ? h[0] - end : start - h[1];
    if (gap < buffer * MIN && (near === null || gap < near.gap)) near = { a, gap };
  }
  const to = at.minutes + duration;
  const inside = (spans: readonly (readonly [number, number])[]) => spans.some(([f, u]) => f <= at.minutes && to <= u);
  if (!inside(workedOn(calendar, at.worker, at.date))) {
    const hours = hoursOn(member(calendar, at.worker).hours, at.date);
    if (inside(hours)) asks.push({ kind: "off" });
    else {
      const covered = hours.reduce((n, [f, u]) => n + Math.max(0, Math.min(u, to) - Math.max(f, at.minutes)), 0);
      asks.push({ kind: "hours", minutes: duration - covered });
    }
  }
  if (near !== null) asks.push({ kind: "buffer", next: near.a, gap: Math.round(near.gap / MIN) });
  if (start < now) asks.push({ kind: "past", minutes: Math.round((now - start) / MIN) });
  const coverage = member(calendar, at.worker).coverage;
  if (placing !== null && coverage !== "all" && (placing.postal_code === null || !coverage.includes(placing.postal_code))) asks.push({ kind: "area" });
  return asks.length === 0 ? { kind: "fits" } : { kind: "ask", asks };
}

/** A worker's starts on a local day that fit, on the calendar's step from midnight, past its notice. */
export function freeStarts(calendar: Calendar, appointments: readonly Appointment[], placing: Placing | null, worker: number, date: string, now: number): number[] {
  const { step_minutes: step, notice_minutes: notice } = calendar.settings;
  const soonest = now + notice * MIN;
  const out: number[] = [];
  for (let m = 0; m + calendar.settings.duration_minutes <= 24 * 60; m += step) {
    const at = instantAt(calendar.time_zone, date, m);
    if (at === null || Date.parse(at) < soonest) continue;
    if (verdictOf(calendar, appointments, placing, { worker, date, minutes: m }, now).kind === "fits") out.push(m);
  }
  return out;
}

function member(calendar: Calendar, worker: number) {
  const w = calendar.workers.find((x) => x.worker_id === worker);
  if (w === undefined) throw new Error(`worker ${worker} is not in calendar ${calendar.id}`);
  return w;
}
