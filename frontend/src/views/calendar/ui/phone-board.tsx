import { Button, Count, cn } from "@evinvest/uikit";
import { Ban, CalendarDays, Check, ChevronRight, Hourglass, List, Map as MapIcon, Settings, TriangleAlert, User } from "lucide-react";
import { useState } from "react";

import { type Appointment, type Calendar, dayTitle, hhmm, wallOf, workerColor } from "@/entities/calendar";
import { type Lead, contactOf } from "@/entities/lead";
import { useLocale, useT } from "@/shared/i18n";

import { spanOf, workedOn } from "../model/board";
import type { Need } from "../model/needs";
import type { Target, Verdict } from "../model/rules";
import { unclosed, useSubLine } from "./appointment-block";
import { CalendarPicker } from "./calendar-picker";
import type { Dragged } from "../model/use-place";
import { Countdown, useWish, waitText } from "./parts";
import { NeedCard, WaitingCard } from "./rails";
import { SplitMap } from "./split-map";

type Tab = "today" | "waiting" | "map";

export interface PhoneBoardProps {
  calendar: Calendar;
  calendars: Calendar[];
  onCreate: (() => void) | null;
  onCalendar: (id: number) => void;
  day: string;
  appointments: Appointment[];
  waiting: Lead[];
  needs: Need[];
  held: Appointment[];
  now: number;
  onOpen: (a: Appointment) => void;
  onPick: (lead: Lead) => void;
  onSettings: (() => void) | null;
  onPlace: ((d: Dragged, at: Target, verdict: Verdict) => void) | null;
}

/** The board on a phone (Figma P1): what needs you, the day's jobs by worker, the leads waiting, the map. */
export function PhoneBoard({ calendar, calendars, onCreate, onCalendar, day, appointments, waiting, needs, held, now, onOpen, onPick, onSettings, onPlace }: PhoneBoardProps) {
  const t = useT();
  const locale = useLocale();
  const [tab, setTab] = useState<Tab>("today");
  const [only, setOnly] = useState<number | null>(null);
  const tz = calendar.time_zone;
  const nowWall = wallOf(now, tz);
  const active = calendar.workers.filter((w) => w.active);
  const on = active.filter((w) => workedOn(calendar, w.worker_id, day).length > 0);
  const off = active.filter((w) => !on.includes(w)).map((w) => w.name.split(" ")[0]);
  const jobs = appointments
    .filter((a) => a.booking.start_at !== null && a.booking.status !== "canceled")
    .map((a) => spanOf(a, calendar))
    .filter((s) => s.date === day)
    .sort((a, b) => a.from - b.from);
  const shown = only === null ? jobs : jobs.filter((s) => s.appt.booking.worker_id === only);
  const expiring = held.filter((a) => a.booking.hold_until !== null && Date.parse(a.booking.hold_until) - now < 15 * 60_000);
  const firstWaiting = waiting[0];
  const nowAt = day === nowWall.date ? shown.findIndex((s) => s.from > nowWall.minutes) : -1;

  const tabs = [
    { id: "today", icon: CalendarDays, label: t("cal.today"), badge: 0 },
    { id: "waiting", icon: List, label: t("cal.phone.waiting"), badge: waiting.length },
    { id: "map", icon: MapIcon, label: t("cal.phone.map"), badge: 0 },
  ] as const;

  return (
    <div className="flex flex-col gap-4 pb-20">
      <header className="flex flex-col">
        <CalendarPicker calendar={calendar} calendars={calendars} onPick={onCalendar} onCreate={onCreate} />
        <span className="text-xs text-ink-soft">{[dayTitle(day, locale), t("cal.phone.on", { n: on.length }), off.length > 0 && t("cal.phone.off", { names: off.join(", ") })].filter(Boolean).join(" · ")}</span>
      </header>

      {tab === "today" && (
        <>
          <section className="flex flex-col gap-2">
            <h2 className="flex justify-between font-mono text-caption tracking-wide text-ink-faint uppercase">
              {t("cal.needs")}
              <span>{needs.length + expiring.length + (firstWaiting === undefined ? 0 : 1)}</span>
            </h2>
            {needs.map((n) => (
              <NeedCard key={`${n.kind}/${n.appt.lead_id}`} need={n} calendar={calendar} appointments={appointments} onPlace={onPlace} onOpen={() => onOpen(n.appt)} />
            ))}
            {expiring.map((a) => (
              <button key={a.lead_id} type="button" onClick={() => onOpen(a)} className="flex items-center gap-2.5 rounded-md border border-tint-warn-edge bg-tint-warn-wash px-3 py-2.5 text-left">
                <Hourglass aria-hidden className="size-4 text-accent-warn" />
                <span className="flex min-w-0 flex-1 flex-col">
                  <span className="truncate text-sm font-medium text-ink">{contactOf(a.pii).name ?? a.lead_id}</span>
                  <span className="text-xs text-accent-warn">{t("cal.phone.holdEnds")}</span>
                </span>
                {a.booking.hold_until !== null && <Countdown until={a.booking.hold_until} />}
              </button>
            ))}
            {firstWaiting !== undefined && <FirstWaiting lead={firstWaiting} calendar={calendar} now={now} onAssign={() => onPick(firstWaiting)} />}
            {waiting.length > 1 && (
              <button type="button" onClick={() => setTab("waiting")} className="flex items-center gap-2.5 rounded-md border border-border bg-card px-3 py-3 text-left text-sm text-ink">
                <List aria-hidden className="size-4 text-ink-soft" />
                <span className="flex-1">{t("cal.phone.more", { n: waiting.length - 1 })}</span>
                <ChevronRight aria-hidden className="size-4 text-ink-faint" />
              </button>
            )}
          </section>
          <section className="flex flex-col gap-2">
            <h2 className="flex justify-between font-mono text-caption tracking-wide text-ink-faint uppercase">
              {t("cal.phone.today")}
              {day === nowWall.date && <span className="normal-case">{t("cal.phone.now", { time: hhmm(nowWall.minutes) })}</span>}
            </h2>
            <div className="flex gap-1.5 overflow-x-auto">
              <Button size="sm" variant={only === null ? "primary" : "ghost"} onClick={() => setOnly(null)}>
                {t("cal.workers.all")}
              </Button>
              {on.map((w) => (
                <Button key={w.worker_id} size="sm" variant={only === w.worker_id ? "primary" : "ghost"} onClick={() => setOnly(only === w.worker_id ? null : w.worker_id)}>
                  {w.name.split(" ")[0]} <Count count={jobs.filter((s) => s.appt.booking.worker_id === w.worker_id).length} />
                </Button>
              ))}
            </div>
            {shown.length === 0 && <p className="text-sm text-ink-soft">{t("cal.phone.noJobs")}</p>}
            {shown.map((s, i) => (
              <div key={s.appt.lead_id} className="contents">
                {i === nowAt && <NowLine minutes={nowWall.minutes} />}
                <JobRow appt={s.appt} calendar={calendar} now={now} onOpen={() => onOpen(s.appt)} />
              </div>
            ))}
            {nowAt === -1 && day === nowWall.date && shown.length > 0 && <NowLine minutes={nowWall.minutes} />}
          </section>
        </>
      )}
      {tab === "waiting" && (
        <section className="flex flex-col gap-2">
          {waiting.length === 0 && <p className="text-sm text-ink-soft">{t("cal.waiting.none")}</p>}
          {waiting.map((l) => (
            <WaitingCard key={l.lead_id} lead={l} calendar={calendar} now={now} late={l.created_at !== null && now - Date.parse(l.created_at) > calendar.settings.notice_minutes * 60_000} dragged={false} onDrag={null} onPick={() => onPick(l)} />
          ))}
        </section>
      )}
      {tab === "map" && (
        <div className="-mx-4 flex h-[70dvh]">
          <SplitMap calendar={calendar} date={day} appointments={appointments} waiting={waiting} now={now} onPlace={onPlace === null ? null : (l, at, v) => onPlace({ kind: "lead", lead: l }, at, v)} />
        </div>
      )}

      <nav className="fixed inset-x-0 bottom-0 z-40 flex border-t border-border bg-background pb-[env(safe-area-inset-bottom,0px)]">
        {tabs.map((x) => (
          <button key={x.id} type="button" onClick={() => setTab(x.id)} className={cn("flex flex-1 flex-col items-center gap-0.5 py-2 text-xs", tab === x.id ? "text-primary-ink" : "text-ink-soft")}>
            <span className="relative">
              <x.icon aria-hidden className="size-5" />
              {x.badge > 0 && <Count count={x.badge} className="absolute -top-1.5 -right-3" />}
            </span>
            {x.label}
          </button>
        ))}
        {onSettings !== null && (
          <button type="button" onClick={onSettings} className="flex flex-1 flex-col items-center gap-0.5 py-2 text-xs text-ink-soft">
            <Settings aria-hidden className="size-5" />
            {t("cal.phone.unit")}
          </button>
        )}
      </nav>
    </div>
  );
}

function NowLine({ minutes }: { minutes: number }) {
  return (
    <div aria-hidden className="flex items-center gap-2">
      <span className="size-2 rounded-full bg-accent-error" />
      <span className="h-px flex-1 bg-accent-error" />
      <span className="font-mono text-caption text-accent-error">{hhmm(minutes)}</span>
    </div>
  );
}

function FirstWaiting({ lead, calendar, now, onAssign }: { lead: Lead; calendar: Calendar; now: number; onAssign: () => void }) {
  const t = useT();
  const c = contactOf(lead.pii);
  const wish = useWish(lead.booking, calendar.time_zone);
  return (
    <div className="flex items-center gap-2.5 rounded-md border border-tint-warn-edge bg-tint-warn-wash px-3 py-2.5">
      <User aria-hidden className="size-4 text-accent-warn" />
      <span className="flex min-w-0 flex-1 flex-col">
        <span className="truncate text-sm font-medium text-ink">{t("cal.phone.waitingFor", { name: c.name ?? c.phone ?? lead.lead_id, wait: lead.created_at === null ? "" : waitText(now - Date.parse(lead.created_at)) })}</span>
        <span className="truncate text-xs text-accent-warn">{[c.need, wish].filter(Boolean).join(" · ")}</span>
      </span>
      <Button size="sm" onClick={onAssign}>
        {t("cal.phone.assign")}
      </Button>
    </div>
  );
}

function JobRow({ appt, calendar, now, onOpen }: { appt: Appointment; calendar: Calendar; now: number; onOpen: () => void }) {
  const b = appt.booking;
  const tz = calendar.time_zone;
  const c = contactOf(appt.pii);
  const sub = useSubLine(appt, tz, now);
  const worker = calendar.workers.find((w) => w.worker_id === b.worker_id);
  const s = b.status;
  const late = unclosed(appt, now);
  return (
    <button
      type="button"
      onClick={onOpen}
      className={cn(
        "relative flex flex-col gap-0.5 overflow-hidden rounded-md border py-2 pr-3 pl-3.5 text-left",
        s === "no_show" ? "border-tint-error-edge bg-tint-error-wash" : late ? "border-tint-warn-edge bg-tint-warn-wash" : s === "held" ? "border-dashed border-chart-6 bg-chart-6/10" : "border-border bg-card",
      )}
    >
      {worker && <span aria-hidden className="absolute inset-y-0 left-0 w-0.75" style={{ background: workerColor(calendar.workers, worker.worker_id) }} />}
      <span className="flex items-center justify-between font-mono text-xs text-ink-soft">
        {b.start_at && hhmm(wallOf(b.start_at, tz).minutes)} · {worker?.name.split(" ")[0] ?? "—"}
        {s === "done" && <Check aria-hidden className="size-3.5 text-positive-ink" />}
        {s === "no_show" && <Ban aria-hidden className="size-3.5 text-accent-error" />}
        {late && <TriangleAlert aria-hidden className="size-3.5 text-accent-warn" />}
        {s === "held" && b.hold_until !== null && <Countdown until={b.hold_until} />}
      </span>
      <span className={cn("text-sm font-medium", s === "done" ? "text-ink-soft" : "text-ink", s === "no_show" && "line-through")}>{c.name ?? c.phone ?? appt.lead_id}</span>
      {sub.text !== "" && <span className={cn("text-xs", sub.tone)}>{sub.text}</span>}
    </button>
  );
}
