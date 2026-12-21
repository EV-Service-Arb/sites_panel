import { useResource } from "@evinvest/api/react";
import { Button, Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle, Field, FieldLabel, Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@evinvest/uikit";
import { useId, useState } from "react";

import { type Calendar, hhmm, instantAt, wallOf } from "@/entities/calendar";
import { type Lead, type LeadBooking, type LeadRef, contactOf } from "@/entities/lead";
import { api } from "@/shared/api";
import { useT } from "@/shared/i18n";
import { minutesOf, normaliseTime } from "@/shared/lib/clock";
import { DayPicker } from "@/shared/ui/day-picker";
import { ErrorState } from "@/shared/ui/error-state";
import { TimeInput } from "@/shared/ui/time-input";

import { useAssign } from "../model/use-assign";
import type { Cell } from "./time-grid";
import { useWaiting } from "./waiting-leads";

/** What opened the dialog: an empty cell (the lead to pick), a waiting lead (the time to pick), or a slot to move. */
export type BookTarget = { cell: Cell } | { lead: Lead } | { move: { brand: string; lead_id: string; booking: LeadBooking } };

/** A slot given: a lead, a day and a time on the calendar's clock, and who of the calendar takes it. */
export function BookDialog({ calendar, target, today, onClose, onBooked }: { calendar: Calendar; target: BookTarget; today: string; onClose: () => void; onBooked: () => void }) {
  const t = useT();
  const id = useId();
  const tz = calendar.time_zone;
  const { read, waiting } = useWaiting(calendar, 0);
  const { busy, assign } = useAssign(onBooked);
  const [state, setState] = useState(() => initial(target, tz, today));
  const set = (patch: Partial<typeof state>) => setState((s) => ({ ...s, ...patch }));
  const moving = "move" in target;
  const leadRef: LeadRef | null = "move" in target ? { brand: target.move.brand, lead: target.move.lead_id } : "lead" in target ? { brand: target.lead.brand, lead: target.lead.lead_id } : state.lead;
  const minutes = minutesOf(normaliseTime(state.time));
  const start = minutes === null || state.day === "" ? null : instantAt(tz, state.day, minutes);
  const keeps = moving ? target.move.booking.worker_id : null;

  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{t(moving ? "cal.move.title" : "cal.book.title")}</DialogTitle>
          <DialogDescription>{t("cal.book.zone", { zone: tz })}</DialogDescription>
        </DialogHeader>
        <form
          className="flex flex-col gap-3"
          onSubmit={(e) => {
            e.preventDefault();
            if (leadRef === null || start === null || state.worker === null) return;
            void assign(leadRef, { worker_id: state.worker, start_at: start }).then((ok) => ok && onClose());
          }}
        >
          {"cell" in target && (
            <Field className="flex flex-col gap-1">
              <FieldLabel htmlFor={`${id}-lead`}>{t("cal.book.lead")}</FieldLabel>
              {read.status === "error" ? (
                <ErrorState failure={read.failure} onRetry={read.reload} />
              ) : waiting.length === 0 ? (
                read.status === "ok" && <p className="text-sm text-ink-soft">{t("cal.waiting.none")}</p>
              ) : (
                <Select value={state.lead === null ? "" : `${state.lead.brand}/${state.lead.lead}`} onValueChange={(v) => set({ lead: refOf(v) })}>
                  <SelectTrigger id={`${id}-lead`} className="w-full">
                    <SelectValue placeholder={t("cal.book.pickLead")} />
                  </SelectTrigger>
                  <SelectContent>
                    {waiting.map((l) => (
                      <SelectItem key={`${l.brand}/${l.lead_id}`} value={`${l.brand}/${l.lead_id}`}>
                        {[contactOf(l.pii).name ?? contactOf(l.pii).phone ?? l.lead_id, l.location].join(" · ")}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              )}
            </Field>
          )}
          {"lead" in target && <p className="text-sm text-ink">{[contactOf(target.lead.pii).name ?? contactOf(target.lead.pii).phone ?? target.lead.lead_id, target.lead.location].join(" · ")}</p>}
          <div className="flex flex-wrap items-end gap-3">
            <Field className="flex flex-1 flex-col gap-1">
              <FieldLabel htmlFor={`${id}-day`}>{t("slot.day")}</FieldLabel>
              <DayPicker id={`${id}-day`} value={state.day} onChange={(day) => set({ day })} placeholder={t("slot.pickDay")} labels={{ previous: t("pricing.calendar.previous"), next: t("pricing.calendar.next") }} min={today} />
            </Field>
            <TimeInput id={`${id}-time`} label={t("slot.start")} value={state.time} invalid={state.time !== "" && minutes === null} onChange={(time) => set({ time })} />
          </div>
          {state.day !== "" && minutes !== null && start === null && <p className="text-sm text-accent-error">{t("cal.skipped")}</p>}
          {leadRef !== null && start !== null && (
            <WorkerPick calendar={calendar} leadRef={leadRef} start={start} keeps={keeps} value={state.worker} onChange={(worker) => set({ worker })} id={`${id}-worker`} />
          )}
          <div className="flex gap-2">
            <Button type="submit" disabled={busy || leadRef === null || start === null || state.worker === null}>
              {t(moving ? "cal.move" : "cal.book")}
            </Button>
            <Button type="button" variant="ghost" onClick={onClose}>
              {t("slot.cancel")}
            </Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}

function refOf(v: string): LeadRef {
  const i = v.indexOf("/");
  if (i < 0) throw new Error(`${v} is no brand/lead`);
  return { brand: v.slice(0, i), lead: v.slice(i + 1) };
}

function initial(target: BookTarget, tz: string, today: string): { lead: LeadRef | null; day: string; time: string; worker: number | null } {
  if ("cell" in target) return { lead: null, day: target.cell.date, time: hhmm(target.cell.minutes), worker: target.cell.workerId };
  if ("lead" in target) {
    const wished = target.lead.booking.preferred_date;
    return { lead: null, day: wished !== null && wished >= today ? wished : today, time: "", worker: null };
  }
  const start = target.move.booking.start_at;
  if (start === null) throw new Error("a slot to move has a start");
  const w = wallOf(start, tz);
  return { lead: null, day: w.date, time: hhmm(w.minutes), worker: target.move.booking.worker_id };
}

/**
 * Who may take the slot then: the workers with nothing else over it (the server refuses an overlap), each
 * said when it is past their hours, time off or a buffer — the operator's call.
 */
function WorkerPick({ calendar, leadRef, start, keeps, value, onChange, id }: { calendar: Calendar; leadRef: LeadRef; start: string; keeps: number | null; value: number | null; onChange: (w: number | null) => void; id: string }) {
  const t = useT();
  const free = useResource(api(), "/calendars/{id}/appointments/{brand}/{lead}/free", { params: { path: { id: calendar.id, ...leadRef }, query: { start_at: start } } });
  if (free.status === "loading") return <p className="text-sm text-ink-soft">{t("cal.free.loading")}</p>;
  if (free.status === "error") return <p className="text-sm text-accent-error">{free.failure.code === "not_found" ? t("cal.free.notHere") : free.failure.error}</p>;
  const options = [
    ...(keeps === null ? [] : [{ worker_id: keeps, label: t("cal.free.keeps", { name: calendar.workers.find((w) => w.worker_id === keeps)?.name ?? String(keeps) }) }]),
    ...free.data.workers.map((w) => ({ worker_id: w.worker_id, label: w.fits ? w.name : t("cal.free.pastHours", { name: w.name }) })),
  ];
  if (options.length === 0) return <p className="text-sm text-accent-warn">{t("cal.free.nobody")}</p>;
  const chosen = options.some((o) => o.worker_id === value) ? String(value) : "";
  return (
    <Field className="flex flex-col gap-1">
      <FieldLabel htmlFor={id}>{t("cal.worker")}</FieldLabel>
      <Select value={chosen} onValueChange={(v) => onChange(Number(v))}>
        <SelectTrigger id={id} className="w-full">
          <SelectValue placeholder={t("cal.free.pick")} />
        </SelectTrigger>
        <SelectContent>
          {options.map((o) => (
            <SelectItem key={o.worker_id} value={String(o.worker_id)}>
              {o.label}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
    </Field>
  );
}
