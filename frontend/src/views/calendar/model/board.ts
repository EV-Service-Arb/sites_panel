import { type Appointment, type Calendar, type Span, gaps, hoursOn, offOn, wallOf } from "@/entities/calendar";

const DAY = 24 * 60;

/** An appointment on its local day: its minutes, and its column among those it overlaps. */
export interface Placed {
  appt: Appointment;
  date: string;
  from: number;
  to: number;
  col: number;
  cols: number;
}

/** Where an appointment sits on the calendar's wall clock; one running past midnight is cut there. */
export function spanOf(a: Appointment, calendar: Calendar): Omit<Placed, "col" | "cols"> {
  const start = a.booking.start_at;
  if (start === null) throw new Error(`${a.brand}/${a.lead_id} is an appointment without a start`);
  const end = a.booking.end_at ?? new Date(Date.parse(start) + calendar.settings.duration_minutes * 60_000).toISOString();
  const s = wallOf(start, calendar.time_zone);
  const e = wallOf(end, calendar.time_zone);
  return { appt: a, date: s.date, from: s.minutes, to: e.date === s.date ? Math.max(e.minutes, s.minutes + 1) : DAY };
}

/** A day's appointments side by side where they overlap: each run of overlapping ones shares its column count. */
export function placeDay(items: readonly Omit<Placed, "col" | "cols">[]): Placed[] {
  const out: Placed[] = [];
  let run: Placed[] = [];
  let runEnd = -1;
  let colEnds: number[] = [];
  const close = () => {
    for (const p of run) p.cols = colEnds.length;
    run = [];
    colEnds = [];
  };
  for (const it of [...items].sort((a, b) => a.from - b.from || a.to - b.to)) {
    if (it.from >= runEnd) close();
    let col = colEnds.findIndex((end) => end <= it.from);
    if (col < 0) {
      col = colEnds.length;
      colEnds.push(it.to);
    } else colEnds[col] = it.to;
    const p = { ...it, col, cols: 0 };
    run.push(p);
    out.push(p);
    runEnd = Math.max(runEnd, it.to);
  }
  close();
  return out;
}

/** When someone of the calendar works on a local day: each active worker's hours, less their time off. */
export function workedOn(calendar: Calendar, workerId: number, date: string): Span[] {
  const w = calendar.workers.find((x) => x.worker_id === workerId);
  if (w === undefined) throw new Error(`worker ${workerId} is not in calendar ${calendar.id}`);
  if (!w.active) return [];
  const off = offOn(w.time_off, calendar.time_zone, date);
  return hoursOn(w.hours, date).flatMap(([from, to]) => gaps(off, from, to));
}

/** The whole hours the grid shows: the workers' hours and the appointments, or the whole day when there is neither. */
export function gridHours(calendar: Calendar, dates: readonly string[], placed: readonly Placed[]): Span {
  const spans = [...calendar.workers.flatMap((w) => dates.flatMap((d) => workedOn(calendar, w.worker_id, d))), ...placed.map((p) => [p.from, p.to] as const)];
  if (spans.length === 0) return [0, DAY];
  return [Math.floor(Math.min(...spans.map((s) => s[0])) / 60) * 60, Math.ceil(Math.max(...spans.map((s) => s[1])) / 60) * 60];
}
