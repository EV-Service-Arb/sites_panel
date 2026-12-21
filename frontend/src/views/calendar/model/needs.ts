import { JOB_LIMITS } from "@evinvest/sites-contract";

import { type Appointment, wallOf } from "@/entities/calendar";

/** What on the board waits on an operator (Figma D1 "Needs you"): a job running late, a slot nobody closed, today's no-show, a job not paid. */
export type Need = { kind: "late" | "unclosed" | "no_show" | "unpaid"; appt: Appointment };

const ORDER = { late: 0, unclosed: 1, no_show: 2, unpaid: 3 } as const;

/** Minutes a booked job is past its ETA (else its start) with its worker not on site, once past sites' job_late threshold; null otherwise. */
export function lateBy(a: Appointment, now: number): number | null {
  const b = a.booking;
  if (b.status !== "booked" || b.start_at === null || b.progress?.step === "on_site") return null;
  const due = Math.max(Date.parse(b.start_at), b.progress?.eta_at ? Date.parse(b.progress.eta_at) : 0);
  const minutes = Math.floor((now - due) / 60_000);
  return minutes > JOB_LIMITS.lateAfterMinutes ? minutes : null;
}

export function needsOf(appointments: readonly Appointment[], tz: string, now: number): Need[] {
  const today = wallOf(now, tz).date;
  return appointments
    .flatMap((a): Need[] => {
      const b = a.booking;
      if (b.start_at === null) return [];
      const date = wallOf(b.start_at, tz).date;
      if (b.status === "booked" && b.end_at !== null && Date.parse(b.end_at) < now) return [{ kind: "unclosed", appt: a }];
      if (lateBy(a, now) !== null) return [{ kind: "late", appt: a }];
      if (b.status === "no_show" && b.no_show_decision === null && date === today) return [{ kind: "no_show", appt: a }];
      if (b.status === "done" && a.paid_at === null && date <= today) return [{ kind: "unpaid", appt: a }];
      return [];
    })
    .sort((x, y) => ORDER[x.kind] - ORDER[y.kind] || (x.appt.booking.start_at ?? "").localeCompare(y.appt.booking.start_at ?? ""));
}
