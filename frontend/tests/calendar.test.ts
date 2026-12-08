import { describe, expect, it } from "vitest";

import { addDays, mondayOf, wallOf } from "@/entities/calendar";
import { gaps, offOn, placeDay } from "@/views/calendar/model/board";

describe("a calendar's wall clock", () => {
  it("reads instants on the calendar's zone, across the autumn change", () => {
    expect(wallOf("2026-10-24T08:00:00Z", "Europe/Paris")).toEqual({ date: "2026-10-24", minutes: 600 });
    expect(wallOf("2026-10-26T08:00:00Z", "Europe/Paris")).toEqual({ date: "2026-10-26", minutes: 540 });
    expect(wallOf("2026-12-08T23:30:00Z", "Europe/Paris")).toEqual({ date: "2026-12-09", minutes: 30 });
  });

  it("counts days and finds the week's Monday", () => {
    expect(mondayOf("2026-12-13")).toBe("2026-12-07");
    expect(mondayOf("2026-12-07")).toBe("2026-12-07");
    expect(addDays("2026-12-31", 1)).toBe("2027-01-01");
  });

  it("cuts time off to the local day", () => {
    const off = [{ from: "2026-12-10T23:00:00Z", to: "2026-12-12T23:00:00Z" }];
    expect(offOn(off, "Europe/Paris", "2026-12-10")).toEqual([]);
    expect(offOn(off, "Europe/Paris", "2026-12-11")).toEqual([[0, 1440]]);
    expect(offOn(off, "Europe/Paris", "2026-12-13")).toEqual([]);
  });

  it("leaves the gaps between spans", () => {
    expect(gaps([[600, 720], [540, 660]], 480, 1080)).toEqual([[480, 540], [720, 1080]]);
  });
});

describe("a day's appointments", () => {
  const at = (from: number, to: number) => ({ appt: { lead_id: `${from}` } as never, date: "2026-12-08", from, to });

  it("share columns only while they overlap", () => {
    const placed = placeDay([at(540, 600), at(540, 600), at(600, 660), at(720, 780)]);
    expect(placed.map((p) => [p.from, p.col, p.cols])).toEqual([
      [540, 0, 2],
      [540, 1, 2],
      [600, 0, 1],
      [720, 0, 1],
    ]);
  });
});
