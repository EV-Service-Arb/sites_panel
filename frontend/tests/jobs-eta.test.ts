import { afterEach, expect, it, vi } from "vitest";

import { etaSms, reviewSms } from "@/views/jobs/model/customer-text";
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
  locale: "fr",
  brand_name: "Aquafix",
} as unknown as Slotted;

const body = (sms: string | null) => decodeURIComponent(sms?.split("?body=")[1] ?? "");

afterEach(() => vi.unstubAllGlobals());

// iOS opens `sms:` only inside the tap's own task: after an awaited request it is no longer a user gesture.
it("opens the customer's text before the progress is answered", async () => {
  vi.stubGlobal("fetch", async () => new Response(JSON.stringify({ event_id: "0199b3a0-6c00-7000-8000-000000000001" }), { headers: { "content-type": "application/json" } }));
  const assign = vi.fn();
  vi.stubGlobal("window", { location: { assign } });

  const told = tellEta(job, "Yanis Benali", 15, "fr"); // nothing awaited yet: still the tap's task
  expect(assign).toHaveBeenCalledOnce();
  expect(assign.mock.calls[0]?.[0]).toMatch(/^sms:\+33612345678\?body=/);
  expect(await told).toBeNull();
});

// The customer reads what the landing spoke to them in, and knows the brand by its name, not its id.
it("texts the customer in their own language, naming the brand", () => {
  expect(body(etaSms(job, "Yanis Benali", "2026-12-21T09:24:00Z", "fr"))).toBe("Aquafix : Bonjour Léa, c'est Yanis. Je suis en route, j'arrive à 10:24.");
  expect(body(etaSms(job, "Yanis Benali", "2026-12-21T09:24:00Z", "en"))).toBe("Aquafix: Hi Léa, it's Yanis. I'm on my way, I'll be there at 10:24.");
  const url = "https://aquafix.top/avis/royat?r=p-1";
  expect(body(reviewSms(job, url, "fr"))).toBe(`Aquafix : Merci Léa ! Votre avis compte beaucoup pour nous : ${url}`);
  expect(body(reviewSms(job, url, "en"))).toBe(`Aquafix: Thank you Léa! Your review means a lot to us: ${url}`);
});
