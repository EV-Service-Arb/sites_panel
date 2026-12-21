import { afterEach, expect, it, vi } from "vitest";

import { tellEta } from "@/views/jobs/model/eta";
import type { Slotted } from "@/views/jobs/model/job";

import { NO_BOOKING } from "./fixtures";

const job = {
  brand: "aquafix",
  lead_id: "p-1",
  customer: { name: "Léa Martin", phone: "+33612345678" },
  time_zone: "Europe/Paris",
  start: "2026-12-21T09:00:00Z",
  tz: "Europe/Paris",
  day: "2026-12-21",
  booking: { ...NO_BOOKING, status: "booked", start_at: "2026-12-21T09:00:00Z" },
} as unknown as Slotted;

const t = (key: string) => key;

afterEach(() => vi.unstubAllGlobals());

// iOS opens `sms:` only inside the tap's own task: after an awaited request it is no longer a user gesture.
it("opens the customer's text before the progress is answered", async () => {
  vi.stubGlobal("fetch", async () => new Response(JSON.stringify({ event_id: "0199b3a0-6c00-7000-8000-000000000001" }), { headers: { "content-type": "application/json" } }));
  const assign = vi.fn();
  vi.stubGlobal("window", { location: { assign } });

  const told = tellEta(job, "Yanis Benali", 15, t); // nothing awaited yet: still the tap's task
  expect(assign).toHaveBeenCalledOnce();
  expect(assign.mock.calls[0]?.[0]).toMatch(/^sms:\+33612345678\?body=/);
  expect(await told).toBeNull();
});
