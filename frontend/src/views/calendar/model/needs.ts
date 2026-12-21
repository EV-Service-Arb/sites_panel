import { type Appointment, wallOf } from "@/entities/calendar";

/** What on the board waits on an operator (Figma D1 "Needs you"): a slot nobody closed, today's no-show, a job not paid. */
export type Need = { kind: "unclosed" | "no_show" | "unpaid"; appt: Appointment };

const ORDER = { unclosed: 0, no_show: 1, unpaid: 2 } as const;

export function needsOf(appointments: readonly Appointment[], tz: string, now: number): Need[] {
  const today = wallOf(now, tz).date;
  return appointments
    .flatMap((a): Need[] => {
      const b = a.booking;
      if (b.start_at === null) return [];
      const date = wallOf(b.start_at, tz).date;
      if (b.status === "booked" && b.end_at !== null && Date.parse(b.end_at) < now) return [{ kind: "unclosed", appt: a }];
      if (b.status === "no_show" && date === today) return [{ kind: "no_show", appt: a }];
      if (b.status === "done" && a.paid_at === null && date <= today) return [{ kind: "unpaid", appt: a }];
      return [];
    })
    .sort((x, y) => ORDER[x.kind] - ORDER[y.kind] || (x.appt.booking.start_at ?? "").localeCompare(y.appt.booking.start_at ?? ""));
}
