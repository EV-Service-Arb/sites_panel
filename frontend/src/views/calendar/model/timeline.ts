import type { BookingStatus } from "@evinvest/sites-contract";

import type { LeadCard, LeadEvent } from "@/entities/lead";
import { fieldsOf } from "@/entities/lead";

/** A step of a lead's way to a paid job; a new kind of event is a row of `KINDS` and, when expected, of `nextOf`. */
export type StepKind =
  | "created"
  | "requested"
  | "assigned"
  | "set"
  | "paid"
  | "refunded"
  | "hold_moved"
  | "cleared"
  | "on_the_way"
  | "on_site"
  | "done"
  | "no_show"
  | "decided"
  | "canceled"
  | "payment";

/** Photos and calls are told inside the steps they back (`photosOf`, `callsOf`), not as steps. */
const KINDS: Record<string, (e: LeadEvent) => StepKind> = {
  "lead.created": () => "created",
  "booking.requested": () => "requested",
  "booking.assigned": () => "assigned",
  "booking.set": () => "set",
  "booking.paid": () => "paid",
  "booking.refunded": () => "refunded",
  "booking.hold_extended": () => "hold_moved",
  "booking.cleared": () => "cleared",
  "booking.progressed": (e) => {
    const s = fieldsOf(e.properties).step;
    if (s !== "on_the_way" && s !== "on_site") throw new Error(`${e.id}: a booking.progressed to ${String(s)}`);
    return s;
  },
  "booking.status_changed": (e) => {
    const s = fieldsOf(e.properties).status;
    if (s !== "done" && s !== "no_show" && s !== "canceled") throw new Error(`${e.id}: a booking.status_changed to ${String(s)}`);
    return s;
  },
  "booking.no_show_decided": () => "decided",
  "payment.received": () => "payment",
};

/** What is still to come from where the booking stands. */
function nextOf({ booking: b, paid_at }: LeadCard["lead"]): StepKind[] {
  const on: Record<BookingStatus, StepKind[]> = {
    none: [],
    requested: ["assigned"],
    held: ["paid", "on_the_way", "on_site", "done", "payment"],
    booked: [...(b.progress === null ? (["on_the_way", "on_site"] as const) : b.progress.step === "on_the_way" ? (["on_site"] as const) : []), "done", "payment"],
    done: ["payment"],
    no_show: b.no_show_decision === null ? ["decided"] : [],
    canceled: [],
  };
  return on[b.status].filter((k) => !(k === "payment" && paid_at !== null));
}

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
  return [...taken, ...nextOf(lead).map((kind) => ({ kind, event: null }))];
}

/** A photo of the job, as its `booking.photo_added` says. */
export interface EventPhoto {
  id: string;
  role: string;
  at: string;
}

/** The photos the worker took for the slot a closing event closed: those after the slot's last (re)assignment, up to it. */
export function photosOf(events: readonly LeadEvent[], closing: LeadEvent): EventPhoto[] {
  const until = events.indexOf(closing);
  const from = events.slice(0, until).findLastIndex((e) => e.type === "booking.assigned" || e.type === "booking.set");
  return events.slice(from + 1, until).flatMap((e) => {
    if (e.type !== "booking.photo_added") return [];
    const p = fieldsOf(e.properties);
    if (typeof p.photoId !== "string" || typeof p.role !== "string") throw new Error(`${e.id}: a booking.photo_added without its photo`);
    return [{ id: p.photoId, role: p.role, at: e.occurred_at }];
  });
}

/** When the worker phoned the customer from the app, before `closing`. */
export function callsOf(events: readonly LeadEvent[], closing: LeadEvent): string[] {
  return events.slice(0, events.indexOf(closing)).flatMap((e) => (e.type === "booking.called" ? [e.occurred_at] : []));
}
