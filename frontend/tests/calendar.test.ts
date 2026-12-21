import { describe, expect, it } from "vitest";

import { NO_BOOKING } from "./fixtures";

import { type Appointment, addDays, gaps, mondayOf, offOn, wallOf } from "@/entities/calendar";
import { placeDay } from "@/views/calendar/model/board";
import { lateBy, needsOf } from "@/views/calendar/model/needs";
import { brandCurrencyOf } from "@/entities/pricing";
import { paymentFrom } from "@/features/record-payment/model/payment";
import { EMPTY_DRAFT, NO_ROUTING, bodyOf, memberRoutingOf, routingCurrencyOf, routingDraftOf } from "@/views/calendar/model/draft";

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

describe("a calendar's routing, as the editor says it", () => {
  it("leaves a member's coverage and priority unsaid until the operator says both", () => {
    expect(memberRoutingOf(NO_ROUTING)).toBeNull();
    expect(memberRoutingOf({ coverage: "all", codes: "", priority: "" })).toBeNull();
    expect(memberRoutingOf({ coverage: null, codes: "", priority: "100" })).toBeNull();
    expect(memberRoutingOf({ coverage: "all", codes: "", priority: "100" })).toEqual({ coverage: "all", priority_bp: 10_000 });
    expect(memberRoutingOf({ coverage: "codes", codes: "63000, 63130\n63400", priority: "150.5" })).toEqual({ coverage: ["63000", "63130", "63400"], priority_bp: 15_050 });
    expect(memberRoutingOf({ coverage: "codes", codes: "", priority: "100" })).toBeNull();
    expect(memberRoutingOf({ coverage: "codes", codes: "6300", priority: "100" })).toBeNull();
    expect(memberRoutingOf({ coverage: "all", codes: "", priority: "1000.01" })).toBeNull();
    expect(routingDraftOf({ coverage: ["63000", "63130"], priority_bp: 5_000 })).toEqual({ coverage: "codes", codes: "63000 63130", priority: "50" });
  });

  it("takes a new calendar's currency from what the brand says, and asks it only when nothing does", () => {
    expect(routingCurrencyOf("EUR", { amount: "20", currency: "GBP" })).toBe("EUR");
    expect(routingCurrencyOf(null, { amount: "20", currency: "GBP" })).toBe("GBP");
    expect(routingCurrencyOf(null, null)).toBeNull();
    const d = { ...EMPTY_DRAFT, name: "Royat", time_zone: "Europe/Paris", duration: "60", step: "30", buffer: "0", notice: "60", horizon: "14", explore: "10", window: "90", maturity: "14", prior: "5" };
    expect(EMPTY_DRAFT.routingCurrency).toBeNull();
    expect(bodyOf(d)).toBeNull();
    expect(bodyOf({ ...d, routingCurrency: "EUR" })?.settings.routing.currency).toBe("EUR");
  });
});

describe("the currency a brand says", () => {
  it("is its pricing's, else the one its calendars route in; none when nothing says one, or its calendars disagree", () => {
    expect(brandCurrencyOf("GBP", ["EUR"])).toBe("GBP");
    expect(brandCurrencyOf(null, ["EUR", "EUR"])).toBe("EUR");
    expect(brandCurrencyOf(null, ["EUR", "GBP"])).toBeNull();
    expect(brandCurrencyOf(null, [])).toBeNull();
  });

  it("is asked before money is saved", () => {
    expect(paymentFrom("100", "10", null)).toBeNull();
    expect(paymentFrom("100", "10", "EUR")).toEqual({ billed: 10_000, commission: 1_000, currency: "EUR" });
    const deposit = { ...EMPTY_DRAFT, duration: "60", step: "30", buffer: "0", notice: "60", horizon: "30", explore: "10", window: "90", maturity: "14", prior: "3", routingCurrency: "EUR" as const };
    expect(bodyOf({ ...deposit, deposit: { amount: "20", currency: null } })).toBeNull();
    expect(bodyOf({ ...deposit, deposit: { amount: "20", currency: "EUR" } })?.settings.prepay).toEqual({ amount_cents: 2_000, currency: "EUR" });
  });
});

describe("a booked job running late (sites tells job_late 10 min past its start or ETA)", () => {
  const start = "2026-12-21T09:00:00Z";
  const job = (progress: Appointment["booking"]["progress"]): Appointment =>
    ({ brand: "aquafix", lead_id: "p-1", booking: { ...NO_BOOKING, status: "booked", provider: "native", worker_id: 1, start_at: start, end_at: "2026-12-21T10:00:00Z", progress }, paid_at: null }) as unknown as Appointment;
  const at = (iso: string) => Date.parse(iso);

  it("is late past its start with nobody on the way, by the minutes since the start", () => {
    expect(lateBy(job(null), at("2026-12-21T09:10:00Z"))).toBeNull();
    expect(lateBy(job(null), at("2026-12-21T09:12:00Z"))).toBe(12);
  });

  it("on the way, is late past its ETA, not its start", () => {
    const otw = job({ step: "on_the_way", at: "2026-12-21T08:50:00Z", eta_at: "2026-12-21T09:20:00Z" });
    expect(lateBy(otw, at("2026-12-21T09:25:00Z"))).toBeNull();
    expect(lateBy(otw, at("2026-12-21T09:31:00Z"))).toBe(11);
  });

  it("is never late on site, and needs the operator first", () => {
    expect(lateBy(job({ step: "on_site", at: "2026-12-21T09:40:00Z", eta_at: null }), at("2026-12-21T09:50:00Z"))).toBeNull();
    expect(needsOf([job(null)], "Europe/Paris", at("2026-12-21T09:15:00Z")).map((n) => n.kind)).toEqual(["late"]);
  });

  it("a no-show needs the operator until they decide it", () => {
    const absent = (decision: "close" | null) => ({ ...job(null), booking: { ...job(null).booking, status: "no_show", no_show_decision: decision } }) as Appointment;
    expect(needsOf([absent(null)], "Europe/Paris", at("2026-12-21T09:15:00Z")).map((n) => n.kind)).toEqual(["no_show"]);
    expect(needsOf([absent("close")], "Europe/Paris", at("2026-12-21T09:15:00Z"))).toEqual([]);
  });
});
