import { useResource } from "@evinvest/api/react";

import type { Calendar } from "@/entities/calendar";
import { type Lead, contactOf } from "@/entities/lead";
import { api } from "@/shared/api";
import { gmbParam, useGmbs } from "@/shared/lib/gmbs";
import { useRereadOn } from "@/shared/lib/use-reread-on";

const CLOSED_STAGES = new Set(["lost", "completed", "paid"]);

/**
 * The calendar's open leads without a slot — asked for one on the form, phoned in or typed in — the oldest wait first;
 * the read itself for its loading and failure.
 * shortcut: the brand's latest 200 leads, filtered here; a lead older than those is missed until /leads filters "no slot".
 */
export function useWaiting(calendar: Calendar, version: number) {
  const read = useResource(api(), "/leads", { params: { query: { brand: calendar.brand, gmb: gmbParam(useGmbs()), limit: 200 } } });
  useRereadOn(version, read.reload);
  const waiting: Lead[] =
    read.status === "ok"
      ? read.data.leads
          .filter((l) => l.location !== null && calendar.places.includes(l.location) && l.booking.start_at === null && !CLOSED_STAGES.has(l.stage) && (l.booking.status === "none" || l.booking.status === "requested" || l.booking.status === "canceled"))
          .sort((a, b) => (a.created_at ?? "").localeCompare(b.created_at ?? ""))
      : [];
  return { read, waiting };
}

/** Whether a lead's name, phone, postal code or need holds what the operator typed. */
export function matches(lead: Lead, query: string): boolean {
  const q = query.trim().toLowerCase();
  if (q === "") return true;
  const c = contactOf(lead.pii);
  const digits = q.replace(/\D/g, "");
  return [c.name, c.need, lead.postal_code].some((s) => s?.toLowerCase().includes(q)) || (digits.length >= 3 && (c.phone ?? "").replace(/\D/g, "").includes(digits));
}
