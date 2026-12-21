import { ConfirmDialog } from "@evinvest/uikit";
import { useState } from "react";

import { type Appointment, type Calendar, hhmm, instantAt, wallOf } from "@/entities/calendar";
import { type Lead, contactOf } from "@/entities/lead";
import { useLocale, useT } from "@/shared/i18n";

import { type Ask, type Placing, type Target, type Verdict } from "./rules";
import { useBoardWrites } from "./use-writes";

/** What is being placed on the board: a lead waiting for a slot, or a slot moved. */
export type Dragged = { kind: "lead"; lead: Lead } | { kind: "appt"; appt: Appointment };

export const placingOf = (d: Dragged): Placing => (d.kind === "lead" ? d.lead : d.appt);

/**
 * A drop (or a pick) judged by `verdictOf` turned into a write: a fit books at once, an ask books once the operator
 * says so, a busy start does nothing. A moved slot's toast undoes to where it was.
 */
export function usePlace(calendar: Calendar, onChanged: () => void) {
  const t = useT();
  const locale = useLocale();
  const writes = useBoardWrites(onChanged);
  const [asking, setAsking] = useState<{ d: Dragged; at: Target; asks: Ask[] } | null>(null);
  const tz = calendar.time_zone;
  const nameOf = (id: number) => calendar.workers.find((w) => w.worker_id === id)?.name ?? String(id);
  const who = (d: Dragged) => {
    const c = contactOf(d.kind === "lead" ? d.lead.pii : d.appt.pii);
    return c.name ?? c.phone ?? placingOf(d).lead_id;
  };
  const when = (date: string, minutes: number) => `${new Date(`${date}T00:00:00Z`).toLocaleDateString(locale, { weekday: "short", timeZone: "UTC" })} ${hhmm(minutes)}`;

  const book = async (d: Dragged, at: Target) => {
    const start = instantAt(tz, at.date, at.minutes);
    if (start === null) throw new Error(`${at.date} ${hhmm(at.minutes)} is skipped by ${tz}: the verdict says so first`);
    const ref = { brand: placingOf(d).brand, lead: placingOf(d).lead_id };
    const was = d.kind === "appt" ? d.appt.booking : null;
    const undo =
      was === null || was.worker_id === null || was.start_at === null
        ? null
        : () => {
            const back = { worker_id: was.worker_id as number, start_at: was.start_at };
            const w = wallOf(back.start_at as string, tz);
            void writes.assign(ref, back, t("cal.moved", { name: who(d), worker: nameOf(back.worker_id), when: when(w.date, w.minutes) }), null);
          };
    await writes.assign(ref, { worker_id: at.worker, start_at: start }, t(d.kind === "lead" ? "cal.booked" : "cal.moved", { name: who(d), worker: nameOf(at.worker), when: when(at.date, at.minutes) }), undo);
  };

  const place = (d: Dragged, at: Target, verdict: Verdict) => {
    if (verdict.kind === "fits") void book(d, at);
    else if (verdict.kind === "ask") setAsking({ d, at, asks: verdict.asks });
  };

  const unschedule = (a: Appointment) => {
    const b = a.booking;
    const ref = { brand: a.brand, lead: a.lead_id };
    const d: Dragged = { kind: "appt", appt: a };
    if (b.worker_id === null || b.start_at === null) throw new Error(`${a.lead_id}: only a slot with its worker is on the board`);
    const back = { worker_id: b.worker_id, start_at: b.start_at };
    void writes.clear(ref, t("cal.unscheduled", { name: who(d) }), () => void writes.assign(ref, back, t("cal.undone"), null));
  };

  const askText = (a: Ask, worker: string): string => {
    switch (a.kind) {
      case "hours":
        return t("cal.ask.hours", { name: worker, n: a.minutes });
      case "off":
        return t("cal.ask.off", { name: worker });
      case "buffer": {
        const c = contactOf(a.next.pii);
        return t("cal.ask.buffer", { buffer: calendar.settings.buffer_minutes, gap: a.gap, name: c.name ?? c.phone ?? a.next.lead_id });
      }
      case "past":
        return t("cal.ask.past", { n: a.minutes });
      case "area":
        return t("cal.ask.area", { name: worker });
    }
  };

  const dialog = asking !== null && (
    <ConfirmDialog
      open
      onOpenChange={(o) => !o && setAsking(null)}
      tone="warn"
      title={t("cal.ask.title", { name: nameOf(asking.at.worker), when: when(asking.at.date, asking.at.minutes) })}
      description={
        <span className="flex flex-col gap-1">
          {asking.asks.map((a) => (
            <span key={a.kind}>{askText(a, nameOf(asking.at.worker))}</span>
          ))}
        </span>
      }
      confirmLabel={t("cal.ask.confirm")}
      onConfirm={async () => {
        await book(asking.d, asking.at);
        setAsking(null);
      }}
    />
  );

  return { place, unschedule, askText, dialog, busy: writes.busy };
}
