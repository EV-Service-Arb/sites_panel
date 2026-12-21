import { expect, it } from "vitest";

import type { OwnCalendar } from "@/shared/api/schema";
import { freeOn } from "@/views/jobs/model/free";
import type { Slotted } from "@/views/jobs/model/job";

import { NO_BOOKING } from "./fixtures";

const calendar = {
  calendar_id: 1,
  name: "Plumbing · Lyon",
  time_zone: "Europe/Paris",
  active: true,
  hours: [{ days: ["Monday"], opens: "08:00", closes: "17:00" }],
  time_off: [{ from: "2026-12-21T14:00:00Z", to: "2026-12-22T00:00:00Z" }],
} as unknown as OwnCalendar;

const job = (start: string, end: string | null, status = "booked") =>
  ({ start, tz: "Europe/Paris", day: "2026-12-21", booking: { ...NO_BOOKING, status, start_at: start, end_at: end } }) as unknown as Slotted;

it("is a calendar's hours less the worker's time off there and every job of theirs", () => {
  const jobs = [job("2026-12-21T09:30:00Z", "2026-12-21T10:30:00Z"), job("2026-12-21T12:00:00Z", "2026-12-21T13:00:00Z", "canceled")];
  // Paris is UTC+1: 08:00–17:00 local, the job 10:30–11:30, time off from 15:00.
  expect(freeOn(calendar, "2026-12-21", jobs)).toEqual([
    [480, 630],
    [690, 900],
  ]);
  expect(freeOn(calendar, "2026-12-22", jobs)).toEqual([]);
  expect(freeOn({ ...calendar, active: false }, "2026-12-21", [])).toEqual([]);
});
