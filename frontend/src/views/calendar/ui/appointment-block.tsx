import { cn } from "@evinvest/uikit";
import type { CSSProperties } from "react";

import { type Calendar, STATUS_CLASS, hhmm, initials, shortName, workerColor } from "@/entities/calendar";
import { contactOf } from "@/entities/lead";
import { WhyChip, useWhyLabel } from "@/entities/routing";
import { useT } from "@/shared/i18n";
import { useNow } from "@/shared/lib/use-now";

import type { Placed } from "../model/board";

/** Where a slot may be moved from the calendar: a provider's slot moves at the provider. */
export const movable = (p: Placed) => (p.appt.booking.status === "booked" || p.appt.booking.status === "held") && (p.appt.booking.provider === "native" || p.appt.booking.provider === "manual");

/** "10:00 Léa M. · débouchage · YB": the slot as a block, its worker's colour on the left edge. */
export function AppointmentBlock({ placed, calendar, style, selected, onOpen, onDragStart }: { placed: Placed; calendar: Calendar; style: CSSProperties; selected: boolean; onOpen: () => void; onDragStart: (() => void) | null }) {
  const t = useT();
  const now = useNow(30_000);
  const { appt } = placed;
  const b = appt.booking;
  const c = contactOf(appt.pii);
  const worker = b.worker_id === null ? null : calendar.workers.find((w) => w.worker_id === b.worker_id);
  const holdLeft = b.status === "held" && b.hold_until !== null ? Math.max(0, Math.ceil((Date.parse(b.hold_until) - now) / 60_000)) : null;
  const detail = [c.need, worker && initials(worker.name)].filter(Boolean).join(" · ");
  const drag = onDragStart && movable(placed);
  const why = useWhyLabel(appt);
  return (
    <button
      type="button"
      data-block
      draggable={drag ? true : undefined}
      onDragStart={drag ? onDragStart : undefined}
      onClick={onOpen}
      className={cn(
        "absolute z-10 overflow-hidden rounded-md border py-0.5 pr-1.5 pl-2.5 text-left text-xs leading-tight text-ink",
        STATUS_CLASS[b.status],
        selected && "ring-2 ring-ring",
      )}
      style={style}
    >
      {b.worker_id !== null && <span aria-hidden className="absolute inset-y-0 left-0 w-1" style={{ background: workerColor(calendar.workers, b.worker_id) }} />}
      <span className="block truncate font-medium">
        {hhmm(placed.from)} {c.name === null ? (c.phone ?? appt.lead_id) : shortName(c.name)}
      </span>
      {holdLeft !== null ? (
        <span className="block truncate text-chart-6">{t("cal.held.left", { n: holdLeft })}</span>
      ) : (
        detail !== "" && <span className="block truncate text-ink-soft">{detail}</span>
      )}
      {b.worker_id !== null && <WhyChip kind={why.kind} label={why.label} className="mt-0.5 px-1 py-0 text-caption" />}
    </button>
  );
}
