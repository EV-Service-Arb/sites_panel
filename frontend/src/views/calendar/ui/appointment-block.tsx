import { cn } from "@evinvest/uikit";
import { Ban, Check, TriangleAlert } from "lucide-react";
import type { CSSProperties } from "react";

import { type Appointment, type Calendar, hhmm, wallOf, workerColor } from "@/entities/calendar";
import { contactOf } from "@/entities/lead";
import { WhyChip, useWhyLabel } from "@/entities/routing";
import { useLocale, useT } from "@/shared/i18n";
import { formatCents } from "@/shared/lib/format";

import { lateBy } from "../model/needs";
import { Countdown } from "./parts";

/** Where a slot may be moved from the board: a provider's slot moves at the provider. */
export const movable = (a: Appointment) => (a.booking.status === "booked" || a.booking.status === "held") && (a.booking.provider === "native" || a.booking.provider === "manual");

/** Booked and its end passed with nobody saying how it went. */
export const unclosed = (a: Appointment, now: number) => a.booking.status === "booked" && a.booking.end_at !== null && Date.parse(a.booking.end_at) < now;

type Look = "booked" | "held" | "done" | "no_show" | "unclosed" | "canceled";

const LOOK: Record<Look, string> = {
  booked: "border-border bg-card",
  held: "border-dashed border-chart-6 bg-chart-6/10",
  done: "border-border-subtle bg-card/50",
  no_show: "border-tint-error-edge bg-tint-error-wash",
  unclosed: "border-tint-warn-edge bg-tint-warn-wash",
  canceled: "border-dashed border-border-subtle bg-transparent",
};

const lookOf = (a: Appointment, now: number): Look => {
  const s = a.booking.status;
  if (unclosed(a, now)) return "unclosed";
  if (s === "held" || s === "done" || s === "no_show" || s === "canceled") return s;
  return "booked";
};

/** The line under the name: how it went, else what and where. */
export function useSubLine(a: Appointment, tz: string, now: number): { text: string; tone: string } {
  const t = useT();
  const locale = useLocale();
  const c = contactOf(a.pii);
  const end = a.booking.end_at;
  switch (lookOf(a, now)) {
    case "done":
      if (a.paid_at !== null) return { text: t("cal.block.paid"), tone: "text-positive-ink" };
      return { text: a.quoted_cents === null ? t("cal.block.collect") : t("cal.block.collectAmount", { amount: formatCents(a.quoted_cents, "EUR", locale) }), tone: "text-positive-ink" };
    case "no_show":
      return { text: t("cal.block.noShow"), tone: "text-accent-error" };
    case "unclosed":
      if (end === null) throw new Error("an unclosed slot has an end");
      return { text: t("cal.block.unclosed", { time: hhmm(wallOf(end, tz).minutes) }), tone: "text-accent-warn" };
    default: {
      const late = lateBy(a, now);
      const p = a.booking.progress;
      if (late !== null) return { text: t(p?.step === "on_the_way" ? "cal.block.lateOnTheWay" : "cal.block.late", { min: late }), tone: "text-accent-warn" };
      if (p?.step === "on_the_way" && p.eta_at !== null) return { text: t("cal.block.onTheWay", { time: hhmm(wallOf(p.eta_at, tz).minutes) }), tone: "text-accent-info-ink" };
      if (p?.step === "on_site") return { text: t("cal.block.onSite", { time: hhmm(wallOf(p.at, tz).minutes) }), tone: "text-accent-info-ink" };
      return { text: [c.need, a.postal_code].filter(Boolean).join(" · "), tone: "text-ink-soft" };
    }
  }
}

/** "10:30–11:30 · Léa Martin · Débouchage · 69006": a slot on a lane, its worker's colour on the left edge (Figma Parts 33:31). */
export function AppointmentBlock({ appt, calendar, now, style, selected, onOpen, onDragStart, onDragEnd }: { appt: Appointment; calendar: Calendar; now: number; style: CSSProperties; selected: boolean; onOpen: () => void; onDragStart: (() => void) | null; onDragEnd: () => void }) {
  const b = appt.booking;
  const tz = calendar.time_zone;
  const c = contactOf(appt.pii);
  const look = lookOf(appt, now);
  const sub = useSubLine(appt, tz, now);
  const why = useWhyLabel(appt);
  if (b.start_at === null) throw new Error(`${appt.lead_id}: a block without a start`);
  const from = hhmm(wallOf(b.start_at, tz).minutes);
  const to = b.end_at === null ? null : hhmm(wallOf(b.end_at, tz).minutes);
  const drag = onDragStart !== null && movable(appt) && !unclosed(appt, now);
  return (
    <button
      type="button"
      data-block
      draggable={drag ? true : undefined}
      onDragStart={
        drag
          ? (e) => {
              e.dataTransfer.setData("text/plain", `${appt.brand}/${appt.lead_id}`);
              e.dataTransfer.effectAllowed = "move";
              onDragStart();
            }
          : undefined
      }
      onDragEnd={onDragEnd}
      onClick={onOpen}
      className={cn("absolute z-10 flex flex-col overflow-hidden rounded-md border py-1 pr-1.5 pl-2.5 text-left text-xs leading-tight text-ink", LOOK[look], selected && "ring-2 ring-ring", drag && "cursor-grab")}
      style={style}
    >
      {b.worker_id !== null && look !== "held" && look !== "canceled" && (
        <span aria-hidden className="absolute inset-y-0 left-0 w-0.75" style={{ background: look === "no_show" ? "var(--color-accent-error)" : workerColor(calendar.workers, b.worker_id) }} />
      )}
      <span className="flex items-center justify-between gap-1">
        <span className={cn("truncate font-mono", look === "done" ? "text-ink-soft" : "text-ink-mid")}>{to === null ? from : `${from}–${to}`}</span>
        {look === "done" && <Check aria-hidden className="size-3.5 flex-none text-positive-ink" />}
        {look === "no_show" && <Ban aria-hidden className="size-3.5 flex-none text-accent-error" />}
        {look === "unclosed" && <TriangleAlert aria-hidden className="size-3.5 flex-none text-accent-warn" />}
        {look === "held" && b.hold_until !== null && <Countdown until={b.hold_until} />}
        {look === "booked" && b.worker_id !== null && <WhyChip kind={why.kind} label={why.label} className="min-w-0 truncate px-1 py-0 text-caption" />}
      </span>
      <span className={cn("truncate text-sm font-medium", look === "done" ? "text-ink-soft" : "text-ink", (look === "no_show" || look === "canceled") && "line-through")}>{c.name ?? c.phone ?? appt.lead_id}</span>
      {sub.text !== "" && <span className={cn("truncate", sub.tone)}>{sub.text}</span>}
    </button>
  );
}
