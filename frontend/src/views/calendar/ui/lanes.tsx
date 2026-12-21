import { cn } from "@evinvest/uikit";
import { Ban, Clock, TriangleAlert } from "lucide-react";
import { useState } from "react";

import { type Appointment, type Calendar, hhmm, wallOf, workerColor } from "@/entities/calendar";
import { contactOf } from "@/entities/lead";
import { useLocale, useT } from "@/shared/i18n";

import { type Span, gaps, gridHours, placeDay, spanOf, workedOn } from "../model/board";
import { type Dragged, placingOf } from "../model/use-place";
import { type Target, type Verdict, freeStarts, verdictOf } from "../model/rules";
import { AppointmentBlock } from "./appointment-block";
import { WorkerAvatar } from "./parts";

const HOUR_PX = 60;
const px = (minutes: number) => (minutes / 60) * HOUR_PX;

export interface LanesProps {
  calendar: Calendar;
  date: string;
  /** The window's appointments: a lane judges a drop against every slot its worker holds. */
  appointments: readonly Appointment[];
  now: number;
  selected: [string, string] | null;
  dragged: Dragged | null;
  onDrag: (d: Dragged | null) => void;
  onOpen: (a: Appointment) => void;
  /** Null: the caller may not book. */
  onPlace: ((at: Target, verdict: Verdict) => void) | null;
  /** A click where no job is: the leads to book there. Null: the caller may not book. */
  onCell: ((at: Target) => void) | null;
}

/** "08–17", "08:30–12, 14–18": a day's hours, whole hours short. */
const spansText = (spans: readonly Span[]) => spans.map(([a, b]) => [a, b].map((m) => (m % 60 === 0 ? String(m / 60).padStart(2, "0") : hhmm(m))).join("–")).join(", ");

/** A day in its workers' lanes (Figma D1): hours down, a lane each, the hours off marked, a line at now; a drop judged as it hovers (D5). */
export function Lanes({ calendar, date, appointments, now, selected, dragged, onDrag, onOpen, onPlace, onCell }: LanesProps) {
  const t = useT();
  const locale = useLocale();
  const tz = calendar.time_zone;
  const [hover, setHover] = useState<Target | null>(null);
  const today = wallOf(now, tz);
  const day = appointments.filter((a) => a.booking.start_at !== null && a.booking.status !== "canceled").map((a) => spanOf(a, calendar)).filter((s) => s.date === date);
  const active = calendar.workers.filter((w) => w.active);
  const lanes = active.filter((w) => workedOn(calendar, w.worker_id, date).length > 0 || day.some((s) => s.appt.booking.worker_id === w.worker_id));
  const off = active.filter((w) => !lanes.includes(w));
  const nobody = placeDay(day.filter((s) => s.appt.booking.worker_id === null));
  const placed = lanes.map((w) => ({ w, items: placeDay(day.filter((s) => s.appt.booking.worker_id === w.worker_id)), worked: workedOn(calendar, w.worker_id, date) }));
  const [lo, hi] = gridHours(calendar, [date], [...placed.flatMap((l) => l.items), ...nobody]);
  const rows = Array.from({ length: (hi - lo) / 60 }, (_, i) => lo + i * 60);
  const height = px(hi - lo);
  const step = calendar.settings.step_minutes;
  const duration = calendar.settings.duration_minutes;
  const minuteAt = (e: React.MouseEvent<HTMLElement>) => {
    const y = e.clientY - e.currentTarget.getBoundingClientRect().top;
    return Math.min(Math.max(lo + Math.floor(((y / HOUR_PX) * 60) / step) * step, lo), hi - step);
  };
  const verdict = dragged !== null && hover !== null ? verdictOf(calendar, appointments, placingOf(dragged), hover, now) : null;
  const isNow = date === today.date && today.minutes >= lo && today.minutes < hi;

  return (
    <div className="flex min-h-0 min-w-0 flex-1">
      <div className="flex min-w-0 flex-1 flex-col overflow-auto">
        <div className="sticky top-0 z-30 flex border-b border-border bg-background">
          <div className="w-14 flex-none" />
          {placed.map(({ w, items, worked }) => {
            const first = freeStarts(calendar, appointments, null, w.worker_id, date, now)[0];
            const workedMin = worked.reduce((n, [a, b]) => n + b - a, 0);
            const load = items.filter((p) => p.appt.booking.status !== "no_show").reduce((n, p) => n + p.to - p.from, 0);
            return (
              <div key={w.worker_id} className="flex min-w-48 flex-1 flex-col gap-1.5 border-l border-border px-2.5 pt-2 pb-1.5">
                <div className="flex min-w-0 items-center gap-2">
                  <WorkerAvatar calendar={calendar} worker={w.worker_id} />
                  <div className="flex min-w-0 flex-col">
                    <span className="truncate text-sm font-medium text-ink">{w.name}</span>
                    <span className="truncate font-mono text-caption text-ink-soft">
                      {[worked.length === 0 ? t("cal.lane.off") : spansText(worked), t("cal.jobs.count", { n: items.length }), first === undefined ? t("cal.lane.full") : t("cal.lane.free", { time: hhmm(first) })].join(" · ")}
                    </span>
                  </div>
                </div>
                <div aria-hidden className="h-0.75 rounded-full bg-muted">
                  <div className="h-full rounded-full" style={{ width: `${workedMin === 0 ? 0 : Math.min(100, (load / workedMin) * 100)}%`, background: workerColor(calendar.workers, w.worker_id) }} />
                </div>
              </div>
            );
          })}
          {nobody.length > 0 && <div className="flex min-w-40 flex-1 items-center border-l border-border px-2.5 text-sm text-ink-soft">{t("cal.lane.nobody")}</div>}
        </div>
        <div className="flex">
          <div className="relative w-14 flex-none" style={{ height }}>
            {rows.map((m) => (
              <span key={m} className="absolute right-2 font-mono text-caption text-ink-faint" style={{ top: px(m - lo) + 2 }}>
                {hhmm(m)}
              </span>
            ))}
            {isNow && (
              <span className="absolute right-1 z-20 -translate-y-1/2 rounded-sm bg-accent-error px-1 font-mono text-caption text-on-accent-error" style={{ top: px(today.minutes - lo) }}>
                {hhmm(today.minutes)}
              </span>
            )}
          </div>
          {placed.map(({ w, items, worked }) => (
            <div
              key={w.worker_id}
              role="presentation"
              className="relative min-w-48 flex-1 border-l border-border"
              style={{ height }}
              onDragOver={(e) => {
                if (dragged === null || onPlace === null) return;
                e.preventDefault();
                const at = { worker: w.worker_id, date, minutes: minuteAt(e) };
                setHover((h) => (h?.worker === at.worker && h.minutes === at.minutes ? h : at));
              }}
              onDragLeave={() => setHover(null)}
              onClick={(e) => {
                if (onCell === null || (e.target instanceof Element && e.target.closest("button") !== null)) return;
                onCell({ worker: w.worker_id, date, minutes: minuteAt(e) });
              }}
              onDrop={(e) => {
                e.preventDefault();
                if (dragged === null || onPlace === null) return;
                const at = { worker: w.worker_id, date, minutes: minuteAt(e) };
                onPlace(at, verdictOf(calendar, appointments, placingOf(dragged), at, now));
                setHover(null);
                onDrag(null);
              }}
            >
              {rows.map((m) => (
                <div key={m} className="absolute inset-x-0 border-t border-border-subtle" style={{ top: px(m - lo) }} />
              ))}
              {gaps(worked, lo, hi).map(([from, to]) => (
                <div key={from} className="absolute inset-x-0 bg-muted/40" style={{ top: px(from - lo), height: px(to - from) }}>
                  <span className="absolute bottom-1 left-2 font-mono text-caption text-ink-faint">
                    {from === lo ? t("cal.lane.offUntil", { time: hhmm(to) }) : to === hi ? t("cal.lane.offFrom", { time: hhmm(from) }) : `${hhmm(from)}–${hhmm(to)}`}
                  </span>
                </div>
              ))}
              {items.map((p) => (
                <AppointmentBlock
                  key={`${p.appt.brand}/${p.appt.lead_id}`}
                  appt={p.appt}
                  calendar={calendar}
                  now={now}
                  style={{ top: px(p.from - lo) + 1, height: Math.max(px(p.to - p.from) - 2, 22), left: `calc(${(p.col / p.cols) * 100}% + 4px)`, width: `calc(${100 / p.cols}% - 8px)` }}
                  selected={selected !== null && selected[0] === p.appt.brand && selected[1] === p.appt.lead_id}
                  onOpen={() => onOpen(p.appt)}
                  onDragStart={onPlace === null ? null : () => onDrag({ kind: "appt", appt: p.appt })}
                  onDragEnd={() => {
                    setHover(null);
                    onDrag(null);
                  }}
                />
              ))}
              {hover?.worker === w.worker_id && verdict !== null && <Ghost verdict={verdict} calendar={calendar} top={px(hover.minutes - lo)} height={px(Math.min(duration, hi - hover.minutes))} minutes={hover.minutes} />}
              {isNow && <div aria-hidden className="pointer-events-none absolute inset-x-0 z-20 h-px bg-accent-error" style={{ top: px(today.minutes - lo) }} />}
            </div>
          ))}
          {nobody.length > 0 && (
            <div className="relative min-w-40 flex-1 border-l border-border" style={{ height }}>
              {nobody.map((p) => (
                <AppointmentBlock
                  key={`${p.appt.brand}/${p.appt.lead_id}`}
                  appt={p.appt}
                  calendar={calendar}
                  now={now}
                  style={{ top: px(p.from - lo) + 1, height: Math.max(px(p.to - p.from) - 2, 22), left: 4, right: 4 }}
                  selected={selected !== null && selected[0] === p.appt.brand && selected[1] === p.appt.lead_id}
                  onOpen={() => onOpen(p.appt)}
                  onDragStart={null}
                  onDragEnd={() => onDrag(null)}
                />
              ))}
            </div>
          )}
        </div>
      </div>
      {off.length > 0 && (
        <div className="flex flex-none border-l border-border bg-background">
          {off.map((w) => (
            <div key={w.worker_id} className="flex w-9 flex-col items-center gap-2 pt-2">
              <WorkerAvatar calendar={calendar} worker={w.worker_id} className="size-6" />
              <span className="text-xs whitespace-nowrap text-ink-soft [writing-mode:vertical-rl]">
                {t("cal.lane.offToday", { name: w.name, day: new Date(`${date}T00:00:00Z`).toLocaleDateString(locale, { weekday: "short", timeZone: "UTC" }), days: worksOn(w.hours, locale) })}
              </span>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

/** "Tue–Sat": the weekdays someone works, in a run when they are one. */
function worksOn(hours: Calendar["workers"][number]["hours"], locale: string): string {
  const order = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"] as const;
  const on = order.map((d) => hours.some((h) => h.days.includes(d)));
  const name = (i: number) => new Date(Date.UTC(2024, 0, 1 + i)).toLocaleDateString(locale, { weekday: "short", timeZone: "UTC" });
  const idx = on.flatMap((x, i) => (x ? [i] : []));
  if (idx.length === 0) return "—";
  const run = idx.every((x, k) => k === 0 || x === (idx[k - 1] as number) + 1);
  return run && idx.length > 2 ? `${name(idx[0] as number)}–${name(idx.at(-1) as number)}` : idx.map(name).join(", ");
}

/** The drop under the pointer, as it would land: fits, refused over another job, or asked (Figma D5). */
function Ghost({ verdict, calendar, top, height, minutes }: { verdict: Verdict; calendar: Calendar; top: number; height: number; minutes: number }) {
  const t = useT();
  const tz = calendar.time_zone;
  const to = hhmm(minutes + calendar.settings.duration_minutes);
  const time = `${hhmm(minutes)}–${to}`;
  const [tone, icon, text] =
    verdict.kind === "fits"
      ? (["border-primary-border bg-tint-primary-wash text-primary-ink", null, t("cal.ghost.fits")] as const)
      : verdict.kind === "busy"
        ? ([
            "border-tint-error-edge bg-tint-error-wash text-accent-error",
            <Ban key="i" aria-hidden className="size-3.5" />,
            t("cal.ghost.busy", {
              name: contactOf(verdict.with.pii).name ?? verdict.with.lead_id,
              time: verdict.with.booking.start_at === null ? "" : `${hhmm(wallOf(verdict.with.booking.start_at, tz).minutes)}–${verdict.with.booking.end_at === null ? "" : hhmm(wallOf(verdict.with.booking.end_at, tz).minutes)}`,
            }),
          ] as const)
        : verdict.kind === "ask"
          ? (["border-tint-warn-edge bg-tint-warn-wash text-accent-warn", <Clock key="i" aria-hidden className="size-3.5" />, t(`cal.ghost.${verdict.asks[0]?.kind ?? "hours"}`)] as const)
          : (["border-tint-error-edge bg-tint-error-wash text-accent-error", <TriangleAlert key="i" aria-hidden className="size-3.5" />, t("cal.skipped")] as const);
  return (
    <div aria-hidden className={cn("pointer-events-none absolute inset-x-1 z-30 flex flex-col rounded-md border border-dashed px-2 py-1 text-xs", tone)} style={{ top, height }}>
      <span className="flex items-center justify-between font-mono">
        {time}
        {icon}
      </span>
      <span>{text}</span>
    </div>
  );
}
