import type { BookingStatus } from "@evinvest/sites-contract";

import type { LeadCard, LeadEvent } from "@/entities/lead";
import { fieldsOf } from "@/entities/lead";

/** A step of a lead's way to a paid job; a new kind of event is a row of `KINDS` and, when expected, of `NEXT`. */
export type StepKind = "created" | "requested" | "assigned" | "set" | "paid" | "refunded" | "cleared" | "done" | "no_show" | "canceled" | "payment";

const KINDS: Record<string, (e: LeadEvent) => StepKind> = {
  "lead.created": () => "created",
  "booking.requested": () => "requested",
  "booking.assigned": () => "assigned",
  "booking.set": () => "set",
  "booking.paid": () => "paid",
  "booking.refunded": () => "refunded",
  "booking.cleared": () => "cleared",
  "booking.status_changed": (e) => {
    const s = fieldsOf(e.properties).status;
    if (s !== "done" && s !== "no_show" && s !== "canceled") throw new Error(`${e.id}: a booking.status_changed to ${String(s)}`);
    return s;
  },
  "payment.received": () => "payment",
};

/** What is still to come from where the booking stands. */
const NEXT: Record<BookingStatus, StepKind[]> = {
  none: [],
  requested: ["assigned"],
  held: ["paid", "done", "payment"],
  booked: ["done", "payment"],
  done: ["payment"],
  no_show: [],
  canceled: [],
};

/** A step taken carries its event; one to come has none. */
export interface Step {
  kind: StepKind;
  event: LeadEvent | null;
}

/** The lead → job timeline (Figma D4): the journal's steps in order, then those still to come. */
export function timelineOf({ lead, events }: LeadCard): Step[] {
  const taken = events.flatMap((e) => {
    const kind = KINDS[e.type];
    return kind === undefined ? [] : [{ kind: kind(e), event: e }];
  });
  const next = NEXT[lead.booking.status].filter((k) => !(k === "payment" && lead.paid_at !== null));
  return [...taken, ...next.map((kind) => ({ kind, event: null }))];
}
