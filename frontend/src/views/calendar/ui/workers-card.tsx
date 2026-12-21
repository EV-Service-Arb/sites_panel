import { useResource } from "@evinvest/api/react";
import { DAYS } from "@evinvest/sites-contract";
import { Button, Dialog, DialogContent, DialogHeader, DialogTitle, Field, FieldLabel, Input, Select, SelectContent, SelectItem, SelectTrigger, SelectValue, Switch, cn, toast } from "@evinvest/uikit";
import { Plus, X } from "lucide-react";
import { useId, useState } from "react";

import { type Calendar, type CalendarWorker, type TimeOff, type Worker, addDays, dayTitle, hhmm, instantAt, wallOf, workerColor } from "@/entities/calendar";
import { CommissionField } from "@/features/set-commission";
import { type HoursDraftRow, HoursRowEditor, addHoursRow, hoursDraftOf, hoursValid, removeHoursRow, updateHoursRow } from "@/features/edit-place-settings";
import { api } from "@/shared/api";
import { useLocale, useT } from "@/shared/i18n";
import { minutesOf } from "@/shared/lib/clock";
import { useNow } from "@/shared/lib/use-now";
import { DayPicker } from "@/shared/ui/day-picker";
import { notifyFailure } from "@/shared/ui/notify";

import { NO_ROUTING, type RoutingDraft, memberRoutingOf, routingDraftOf } from "../model/draft";

type Member = Omit<CalendarWorker, "worker_id" | "name" | "updated_at" | "commission_bp">;

/** Who works the calendar (Figma 18d): each one's week at a glance, time off, standing; one opened to edit. */
export function WorkersCard({ calendar, jobs }: { calendar: Calendar; jobs: ReadonlyMap<number, number> }) {
  const t = useT();
  const workers = useResource(api(), "/workers");
  const [open, setOpen] = useState<number | null>(null);
  const [adding, setAdding] = useState(false);
  const byId = new Map((workers.status === "ok" ? workers.data.workers : []).map((w) => [w.id, w]));
  const save = async (w: CalendarWorker, member: Member): Promise<boolean> => {
    const { error } = await api().PUT("/calendars/{id}/workers/{worker}", { params: { path: { id: calendar.id, worker: w.worker_id } }, body: { ...member, expected_updated_at: w.updated_at } });
    if (error) notifyFailure(error, t);
    return error === undefined;
  };

  return (
    <section className="flex flex-col gap-3 rounded-lg border border-border p-4">
      <div className="flex items-center justify-between gap-2">
        <h2 className="font-mono text-xs uppercase tracking-wide text-ink-soft">{t("cal.workers.title", { n: calendar.workers.filter((w) => w.active).length })}</h2>
        <Button variant="outline" size="sm" onClick={() => setAdding(true)}>
          <Plus aria-hidden />
          {t("cal.workers.add")}
        </Button>
      </div>
      <p className="text-sm text-ink-soft">{t("cal.workers.rule")}</p>
      {calendar.workers.length === 0 && <p className="text-sm text-ink-soft">{t("cal.workers.none")}</p>}
      <ul className="flex flex-col gap-2">
        {calendar.workers.map((w) => {
          const who = byId.get(w.worker_id);
          return (
            <li key={w.worker_id} className="flex flex-col gap-2">
              <div className={cn("grid items-center gap-3 rounded-md p-2 grid-cols-(--grid-calendar-worker) hover:bg-hover", open === w.worker_id && "bg-hover", !w.active && "opacity-60")}>
                <button type="button" className="flex items-center gap-2 text-left" onClick={() => setOpen(open === w.worker_id ? null : w.worker_id)}>
                  <span aria-hidden className="size-2 flex-none rounded-full" style={{ background: workerColor(calendar.workers, w.worker_id) }} />
                  <span className="flex flex-col">
                    <span className="text-sm text-ink">{w.name}</span>
                    <span className="text-xs text-ink-soft">{w.active ? t("cal.workers.jobs", { n: jobs.get(w.worker_id) ?? 0 }) : t("cal.workers.inactive")}</span>
                  </span>
                </button>
                <span className="flex min-w-0 flex-col text-sm">
                  <span className="truncate text-ink">{who?.email}</span>
                  {who && <span className={cn("text-xs", who.signed_in ? "text-positive-ink" : "text-ink-soft")}>{t(who.signed_in ? "cal.workers.signedIn" : "cal.workers.invited")}</span>}
                </span>
                <WeekBars hours={w.hours} color={workerColor(calendar.workers, w.worker_id)} />
                <TimeOffText calendar={calendar} rows={w.time_off} />
                <Switch aria-label={t("cal.workers.active", { name: w.name })} checked={w.active} onCheckedChange={(active) => void save(w, { hours: w.hours, time_off: w.time_off, active, coverage: w.coverage, priority_bp: w.priority_bp })} />
              </div>
              {open === w.worker_id && <WorkerEditor key={w.updated_at} calendar={calendar} worker={w} onSave={(m) => save(w, m)} onClose={() => setOpen(null)} />}
            </li>
          );
        })}
      </ul>
      <p className="text-xs text-ink-soft">{t("cal.workers.barsHint")}</p>
      {adding && <AddWorker calendar={calendar} workers={workers.status === "ok" ? workers.data.workers : []} onClose={() => setAdding(false)} onAdded={workers.reload} />}
    </section>
  );
}

/** Mon–Sun, each a bar from midnight down to midnight, filled where the worker's week has them working. */
function WeekBars({ hours, color }: { hours: CalendarWorker["hours"]; color: string }) {
  const t = useT();
  return (
    <span className="flex gap-0.5" aria-label={t("cal.workers.week")}>
      {DAYS.map((day) => (
        <span key={day} title={t(`day.short.${day}`)} className="relative h-8 w-2.5 overflow-hidden rounded-sm bg-muted">
          {hours
            .filter((h) => h.days.includes(day))
            .map((h) => {
              const from = minutesOf(h.opens);
              const to = minutesOf(h.closes);
              if (from === null || to === null) throw new Error(`${h.opens}–${h.closes}: hours the panel checked`);
              return <span key={h.opens} className="absolute inset-x-0" style={{ top: `${(from / 1440) * 100}%`, height: `${((to - from) / 1440) * 100}%`, background: color }} />;
            })}
        </span>
      ))}
    </span>
  );
}

function spanText(o: TimeOff, tz: string, locale: string): string {
  const f = wallOf(o.from, tz);
  const u = wallOf(Date.parse(o.to) - 60_000, tz);
  return `${dayTitle(f.date, locale)} ${hhmm(f.minutes)} – ${dayTitle(u.date, locale)} ${hhmm(u.minutes)}`;
}

/** The time off still ahead, the next first. */
function TimeOffText({ calendar, rows }: { calendar: Calendar; rows: TimeOff[] }) {
  const locale = useLocale();
  const now = useNow();
  const ahead = rows.filter((o) => Date.parse(o.to) > now).sort((a, b) => a.from.localeCompare(b.from));
  const next = ahead[0];
  if (next === undefined) return <span className="text-sm text-ink-soft">—</span>;
  return (
    <span className="text-sm text-accent-warn">
      {spanText(next, calendar.time_zone, locale)}
      {ahead.length > 1 && <span className="text-ink-soft"> +{ahead.length - 1}</span>}
    </span>
  );
}

/** One worker's week (the places' hours rule) and time off, saved together. */
function WorkerEditor({ calendar, worker, onSave, onClose }: { calendar: Calendar; worker: CalendarWorker; onSave: (m: Member) => Promise<boolean>; onClose: () => void }) {
  const t = useT();
  const locale = useLocale();
  const id = useId();
  const tz = calendar.time_zone;
  const [rows, setRows] = useState<HoursDraftRow[]>(() => hoursDraftOf(worker.hours));
  const [off, setOff] = useState<TimeOff[]>(worker.time_off);
  const [routing, setRouting] = useState(() => routingDraftOf(worker));
  const said = memberRoutingOf(routing);
  const [from, setFrom] = useState("");
  const [to, setTo] = useState("");
  const [busy, setBusy] = useState(false);
  const today = wallOf(useNow(), tz).date;
  const addOff = () => {
    const start = instantAt(tz, from, 0);
    const end = instantAt(tz, addDays(to, 1), 0);
    if (start === null || end === null) return toast.error(t("cal.skipped"));
    setOff([...off, { from: start, to: end }]);
    setFrom("");
    setTo("");
  };
  const save = async () => {
    if (said === null) return;
    setBusy(true);
    const hours = rows.map((r) => ({ days: DAYS.filter((d) => r.days.includes(d)), opens: r.opens, closes: r.closes }));
    const ok = await onSave({ hours, time_off: off, active: worker.active, ...said });
    setBusy(false);
    if (ok) onClose();
  };
  const labels = { previous: t("pricing.calendar.previous"), next: t("pricing.calendar.next") };

  return (
    <div className="flex flex-col gap-4 rounded-md border border-border p-4">
      <section className="flex flex-col gap-2">
        <h3 className="text-sm font-medium text-ink">{t("cal.workers.hours")}</h3>
        {rows.length === 0 && <p className="text-sm text-ink-soft">{t("cal.workers.noHours")}</p>}
        {rows.map((row) => (
          <HoursRowEditor key={row.key} rows={rows} row={row} onChange={(patch) => setRows(updateHoursRow(rows, row.key, patch))} onRemove={() => setRows(removeHoursRow(rows, row.key))} />
        ))}
        <Button variant="outline" size="sm" className="self-start" onClick={() => setRows(addHoursRow(rows))}>
          <Plus aria-hidden />
          {t("cal.workers.addHours")}
        </Button>
      </section>
      <section className="flex flex-col gap-2">
        <h3 className="text-sm font-medium text-ink">{t("cal.workers.timeOff")}</h3>
        <ul className="flex flex-col gap-1">
          {off.map((o, i) => (
            <li key={o.from} className="flex items-center justify-between gap-2 font-mono text-sm text-ink">
              {spanText(o, tz, locale)}
              <Button variant="ghost" size="sm" icon aria-label={t("cal.workers.removeOff")} onClick={() => setOff(off.filter((_, j) => j !== i))}>
                <X aria-hidden />
              </Button>
            </li>
          ))}
        </ul>
        <div className="flex flex-wrap items-end gap-2">
          <Field className="flex w-44 flex-col gap-1">
            <FieldLabel htmlFor={`${id}-from`}>{t("cal.workers.offFrom")}</FieldLabel>
            <DayPicker id={`${id}-from`} value={from} onChange={setFrom} placeholder={t("slot.pickDay")} labels={labels} min={today} />
          </Field>
          <Field className="flex w-44 flex-col gap-1">
            <FieldLabel htmlFor={`${id}-to`}>{t("cal.workers.offTo")}</FieldLabel>
            <DayPicker id={`${id}-to`} value={to} onChange={setTo} placeholder={t("slot.pickDay")} labels={labels} min={from === "" ? today : from} />
          </Field>
          <Button variant="outline" size="sm" disabled={from === "" || to === "" || to < from} onClick={addOff}>
            <Plus aria-hidden />
            {t("cal.workers.addOff")}
          </Button>
        </div>
      </section>
      <RoutingFields value={routing} onChange={setRouting} />
      <CommissionField calendar={calendar.id} worker={worker} />
      <div className="flex gap-2">
        <Button disabled={busy || !hoursValid(rows) || said === null} onClick={() => void save()}>
          {t("cal.workers.save")}
        </Button>
        <Button variant="ghost" onClick={onClose}>
          {t("slot.cancel")}
        </Button>
      </div>
    </div>
  );
}

/** A worker into the calendar: one already known, or a new one, who signs in with their email. */
function AddWorker({ calendar, workers, onClose, onAdded }: { calendar: Calendar; workers: Worker[]; onClose: () => void; onAdded: () => void }) {
  const t = useT();
  const id = useId();
  const known = workers.filter((w) => !calendar.workers.some((m) => m.worker_id === w.id));
  const [existing, setExisting] = useState("");
  const [name, setName] = useState("");
  const [email, setEmail] = useState("");
  const [phone, setPhone] = useState("");
  const [busy, setBusy] = useState(false);
  const [routing, setRouting] = useState<RoutingDraft>(NO_ROUTING);
  const said = memberRoutingOf(routing);
  const join = async (worker: number) => {
    if (said === null) throw new Error("the add button waits for the routing");
    const { error } = await api().PUT("/calendars/{id}/workers/{worker}", { params: { path: { id: calendar.id, worker } }, body: { hours: [], time_off: [], active: true, ...said, expected_updated_at: null } });
    if (error) return notifyFailure(error, t);
    toast.positive(t("cal.workers.added"));
    onAdded();
    onClose();
  };
  const submit = async () => {
    setBusy(true);
    if (existing !== "") await join(Number(existing));
    else {
      const { data, error } = await api().POST("/workers", { body: { name, email, phone: phone.trim() === "" ? null : phone.trim() } });
      if (error) notifyFailure(error, t);
      else await join(data.id);
    }
    setBusy(false);
  };
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{t("cal.workers.add")}</DialogTitle>
        </DialogHeader>
        <form
          className="flex flex-col gap-3"
          onSubmit={(e) => {
            e.preventDefault();
            void submit();
          }}
        >
          {known.length > 0 && (
            <Field className="flex flex-col gap-1">
              <FieldLabel htmlFor={`${id}-known`}>{t("cal.workers.known")}</FieldLabel>
              <Select value={existing} onValueChange={setExisting}>
                <SelectTrigger id={`${id}-known`} className="w-full">
                  <SelectValue placeholder={t("cal.workers.known.pick")} />
                </SelectTrigger>
                <SelectContent>
                  {known.map((w) => (
                    <SelectItem key={w.id} value={String(w.id)}>
                      {w.name} · {w.email}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </Field>
          )}
          {existing === "" && (
            <>
              <Field className="flex flex-col gap-1">
                <FieldLabel htmlFor={`${id}-name`}>{t("cal.workers.name")}</FieldLabel>
                <Input id={`${id}-name`} value={name} onChange={(e) => setName(e.target.value)} />
              </Field>
              <Field className="flex flex-col gap-1">
                <FieldLabel htmlFor={`${id}-email`}>{t("cal.workers.email")}</FieldLabel>
                <Input id={`${id}-email`} type="email" value={email} onChange={(e) => setEmail(e.target.value)} />
              </Field>
              <Field className="flex flex-col gap-1">
                <FieldLabel htmlFor={`${id}-phone`}>{t("cal.workers.phone")}</FieldLabel>
                <Input id={`${id}-phone`} type="tel" placeholder="+33…" value={phone} onChange={(e) => setPhone(e.target.value)} />
              </Field>
            </>
          )}
          <RoutingFields value={routing} onChange={setRouting} />
          <div className="flex gap-2">
            <Button type="submit" disabled={busy || said === null || (existing === "" && (name.trim() === "" || email.trim() === ""))}>
              {t("cal.workers.add")}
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

/** Where the member works and how much they are preferred: neither said for them, both asked. */
function RoutingFields({ value, onChange }: { value: RoutingDraft; onChange: (r: RoutingDraft) => void }) {
  const t = useT();
  const id = useId();
  return (
    <section className="flex flex-col gap-2">
      <h3 className="text-sm font-medium text-ink">{t("cal.workers.routing")}</h3>
      <Field className="flex flex-col gap-1">
        <FieldLabel htmlFor={`${id}-coverage`}>{t("cal.workers.coverage")}</FieldLabel>
        <Select value={value.coverage ?? ""} onValueChange={(v) => onChange({ ...value, coverage: v === "all" ? "all" : "codes" })}>
          <SelectTrigger id={`${id}-coverage`} className="w-full">
            <SelectValue placeholder={t("cal.workers.coverage.pick")} />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="all">{t("cal.workers.coverage.all")}</SelectItem>
            <SelectItem value="codes">{t("cal.workers.coverage.codes")}</SelectItem>
          </SelectContent>
        </Select>
      </Field>
      {value.coverage === "codes" && (
        <Field className="flex flex-col gap-1">
          <FieldLabel htmlFor={`${id}-codes`}>{t("cal.workers.codes")}</FieldLabel>
          <Input id={`${id}-codes`} className="font-mono" placeholder="63000 63130" value={value.codes} onChange={(e) => onChange({ ...value, codes: e.target.value })} />
        </Field>
      )}
      <Field className="flex flex-col gap-1">
        <FieldLabel htmlFor={`${id}-priority`}>{t("cal.workers.priority")}</FieldLabel>
        <span className="flex items-center gap-1.5">
          <Input id={`${id}-priority`} className="w-20 text-right tabular-nums" inputMode="decimal" value={value.priority} onChange={(e) => onChange({ ...value, priority: e.target.value })} />
          <span className="text-sm text-ink-soft">%</span>
        </span>
        <span className="text-xs text-ink-soft">{t("cal.workers.priority.hint")}</span>
      </Field>
    </section>
  );
}
