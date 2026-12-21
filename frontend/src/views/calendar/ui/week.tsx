import { Button, Popover, PopoverAnchor, PopoverContent, cn } from "@evinvest/uikit";
import { Check } from "lucide-react";
import { useState } from "react";

import { type Appointment, type Calendar, type Span, dayHead, hhmm, hoursOn, wallOf, workerColor } from "@/entities/calendar";
import { contactOf } from "@/entities/lead";
import { shortName } from "@/entities/calendar";
import { useLocale, useT } from "@/shared/i18n";

import { gridHours, spanOf, workedOn } from "../model/board";
import { type Target, freeStarts, verdictOf } from "../model/rules";
import { type Dragged, placingOf } from "../model/use-place";
import { WorkerAvatar } from "./parts";

export interface WeekProps {
  calendar: Calendar;
  week: string[];
  appointments: readonly Appointment[];
  now: number;
  dragged: Dragged | null;
  onDrag: (d: Dragged | null) => void;
  onDay: (date: string) => void;
  onPlace: ((d: Dragged, at: Target) => void) | null;
}

const STRIP: Record<string, string> = {
  held: "var(--color-chart-6)",
  done: "var(--color-ink-faint)",
  no_show: "var(--color-accent-error)",
};

/** A week by worker (Figma D2): a cell per worker and day — its load, its jobs, its free starts — a drop asking for one of them. */
export function Week({ calendar, week, appointments, now, dragged, onDrag, onDay, onPlace }: WeekProps) {
  const t = useT();
  const locale = useLocale();
  const tz = calendar.time_zone;
  const today = wallOf(now, tz).date;
  const [drop, setDrop] = useState<{ worker: number; date: string; dragged: Dragged } | null>(null);
  const [pick, setPick] = useState<number | null>(null);
  const spans = appointments.filter((a) => a.booking.start_at !== null && a.booking.status !== "canceled").map((a) => spanOf(a, calendar));
  const workers = calendar.workers.filter((w) => w.active);
  const [lo, hi] = gridHours(calendar, week, spans.map((s) => ({ ...s, col: 0, cols: 1 })));
  const pct = (m: number) => `${((m - lo) / (hi - lo)) * 100}%`;
  const duration = calendar.settings.duration_minutes;

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-auto">
      <div className="grid min-w-224" style={{ gridTemplateColumns: "10.5rem repeat(7, minmax(0, 1fr))" }}>
        <div />
        {week.map((d) => (
          <div key={d} className={cn("border-b-2 px-2.5 py-1.5 text-sm", d === today ? "border-primary text-primary-ink" : "border-transparent text-ink-mid")}>
            {dayHead(d, locale)} {d === today && <span className="text-xs text-ink-soft">{t("cal.today").toLowerCase()}</span>}
          </div>
        ))}
        {workers.map((w) => {
          const mine = spans.filter((s) => s.appt.booking.worker_id === w.worker_id);
          const workedMin = week.reduce((n, d) => n + workedOn(calendar, w.worker_id, d).reduce((m, [a, b]) => m + b - a, 0), 0);
          const load = mine.filter((s) => s.date >= week[0]! && s.date <= week[6]! && s.appt.booking.status !== "no_show").reduce((n, s) => n + s.to - s.from, 0);
          return (
            <div key={w.worker_id} className="contents">
              <div className="flex items-center gap-2.5 border-t border-border py-3 pr-2">
                <WorkerAvatar calendar={calendar} worker={w.worker_id} />
                <span className="flex min-w-0 flex-col">
                  <span className="truncate text-sm font-medium text-ink">{w.name}</span>
                  <span className="truncate text-xs text-ink-soft">
                    {t("cal.week.load", { n: mine.filter((s) => s.date >= week[0]! && s.date <= week[6]!).length, pct: workedMin === 0 ? 0 : Math.round((load / workedMin) * 100), hours: Math.round(workedMin / 60) })}
                  </span>
                </span>
              </div>
              {week.map((d) => {
                const worked = workedOn(calendar, w.worker_id, d);
                const hours = hoursOn(w.hours, d);
                const items = mine.filter((s) => s.date === d).sort((a, b) => a.from - b.from);
                const free = d < today ? [] : freeStarts(calendar, appointments, null, w.worker_id, d, now);
                const isDrop = drop?.worker === w.worker_id && drop.date === d;
                const offAll = worked.length === 0 && items.length === 0;
                const timeOff = spansMinus(hours, worked);
                return (
                  <Popover key={d} open={isDrop} onOpenChange={(o) => !o && setDrop(null)}>
                    <PopoverAnchor asChild>
                      <button
                        type="button"
                        onClick={() => onDay(d)}
                        onDragOver={(e) => dragged !== null && onPlace !== null && !offAll && e.preventDefault()}
                        onDrop={(e) => {
                          e.preventDefault();
                          if (dragged === null) return;
                          setDrop({ worker: w.worker_id, date: d, dragged });
                          setPick(null);
                          onDrag(null);
                        }}
                        className={cn(
                          "flex h-37 flex-col gap-1.5 border-t border-l border-border p-2.5 text-left hover:bg-hover",
                          d === today && "bg-tint-primary-wash/40",
                          isDrop && "outline-2 -outline-offset-2 outline-primary",
                          offAll && "bg-muted/30",
                        )}
                      >
                        {offAll ? (
                          <span className="text-xs text-ink-faint">{hours.length > 0 ? t("cal.week.timeOffAll") : t("cal.week.off")}</span>
                        ) : (
                          <>
                            <span className="flex items-baseline justify-between text-xs">
                              <span className="text-ink">{t("cal.jobs.count", { n: items.length })}</span>
                              <span className={cn("font-mono", free.length === 0 ? "text-ink-faint" : "text-primary-ink")}>{free.length === 0 ? t("cal.week.full") : t("cal.week.free", { n: free.length })}</span>
                            </span>
                            <span aria-hidden className="relative h-3 rounded-xs bg-muted/40">
                              {worked.map(([a, b]) => (
                                <span key={a} className="absolute inset-y-0 bg-muted" style={{ left: pct(a), width: `calc(${pct(b)} - ${pct(a)})` }} />
                              ))}
                              {items.map((s) => (
                                <span
                                  key={s.appt.lead_id}
                                  className="absolute inset-y-0.5 rounded-xs"
                                  style={{ left: pct(s.from), width: `calc(${pct(s.to)} - ${pct(s.from)} - 2px)`, background: STRIP[s.appt.booking.status] ?? workerColor(calendar.workers, w.worker_id) }}
                                />
                              ))}
                              {free.map((m) => (
                                <span key={m} className="absolute -bottom-1 h-px border-b border-dashed border-primary" style={{ left: pct(m), width: `calc(${pct(Math.min(hi, m + duration))} - ${pct(m)})` }} />
                              ))}
                            </span>
                            <span className="flex flex-col gap-0.5 text-xs">
                              {items.slice(0, 3).map((s) => {
                                const c = contactOf(s.appt.pii);
                                return (
                                  <span key={s.appt.lead_id} className="truncate">
                                    <span className="font-mono text-ink-faint">{hhmm(s.from)}</span>{" "}
                                    <span className={cn(s.appt.booking.status === "no_show" ? "text-ink-soft line-through" : s.appt.booking.status === "held" ? "text-chart-6" : "text-ink-mid")}>{c.name === null ? (c.phone ?? s.appt.lead_id) : shortName(c.name)}</span>
                                  </span>
                                );
                              })}
                              {items.length > 3 && <span className="text-ink-faint">{t("cal.week.more", { n: items.length - 3 })}</span>}
                            </span>
                            <span className={cn("mt-auto text-xs", timeOff.length > 0 ? "text-accent-warn" : "text-ink-soft")}>
                              {timeOff.length > 0 ? t("cal.week.timeOff", { spans: timeOff.map(([a, b]) => `${hhmm(a)}–${hhmm(b)}`).join(", ") }) : free[0] === undefined ? t("cal.week.noStart") : t("cal.week.firstFree", { time: hhmm(free[0]) })}
                            </span>
                          </>
                        )}
                      </button>
                    </PopoverAnchor>
                    {isDrop && onPlace !== null && <DropPick calendar={calendar} appointments={appointments} now={now} drop={drop} pick={pick} onPick={setPick} onBook={(m) => {
                      onPlace(drop.dragged, { worker: drop.worker, date: drop.date, minutes: m });
                      setDrop(null);
                    }} onCancel={() => setDrop(null)} />}
                  </Popover>
                );
              })}
            </div>
          );
        })}
      </div>
      <Legend lo={lo} hi={hi} />
    </div>
  );
}

/** The spans of `whole` that `part` leaves out: a day's time off within its hours. */
function spansMinus(whole: Span[], part: Span[]): Span[] {
  return whole.flatMap(([a, b]) => {
    const out: Span[] = [];
    let at = a;
    for (const [f, u] of part.filter(([f, u]) => u > a && f < b).sort((x, y) => x[0] - y[0])) {
      if (f > at) out.push([at, f]);
      at = Math.max(at, u);
    }
    if (at < b) out.push([at, b]);
    return out;
  });
}

/** Dropped on a day: the worker's starts that fit the lead that day, one picked and booked. */
function DropPick({ calendar, appointments, now, drop, pick, onPick, onBook, onCancel }: { calendar: Calendar; appointments: readonly Appointment[]; now: number; drop: { worker: number; date: string; dragged: Dragged }; pick: number | null; onPick: (m: number) => void; onBook: (m: number) => void; onCancel: () => void }) {
  const t = useT();
  const locale = useLocale();
  const placing = placingOf(drop.dragged);
  const starts = freeStarts(calendar, appointments, placing, drop.worker, drop.date, now);
  const w = calendar.workers.find((x) => x.worker_id === drop.worker);
  if (w === undefined) throw new Error(`worker ${drop.worker} dropped on without being in the calendar`);
  const c = contactOf(drop.dragged.kind === "lead" ? drop.dragged.lead.pii : drop.dragged.appt.pii);
  const first = w.name.split(" ")[0] ?? w.name;
  const partOf = (m: number) => t(`booking.part.${m < 12 * 60 ? "morning" : m < 18 * 60 ? "afternoon" : "evening"}`);
  const chosen = pick ?? starts[0] ?? null;
  return (
    <PopoverContent align="start" className="flex w-80 flex-col gap-3 p-4">
      <span className="flex items-center gap-2 text-sm font-medium text-ink">
        <WorkerAvatar calendar={calendar} worker={drop.worker} />
        {first} · {dayHead(drop.date, locale)}
      </span>
      <span className="text-xs text-ink-soft">{t("cal.drop.starts", { name: c.name ?? placing.lead_id, duration: calendar.settings.duration_minutes, buffer: calendar.settings.buffer_minutes })}</span>
      {starts.length === 0 ? (
        <span className="text-xs text-ink-soft">{t("cal.drop.none")}</span>
      ) : (
        <span className="flex flex-wrap gap-1.5">
          {starts.map((m) => (
            <Button key={m} size="sm" variant={chosen === m ? "primary" : "outline"} onClick={() => onPick(m)}>
              {hhmm(m)} · {partOf(m)}
              {chosen === m && <Check aria-hidden />}
            </Button>
          ))}
        </span>
      )}
      <span className="flex gap-2">
        {chosen !== null && verdictOf(calendar, appointments, placing, { worker: drop.worker, date: drop.date, minutes: chosen }, now).kind === "fits" && (
          <Button size="sm" onClick={() => onBook(chosen)}>
            <Check aria-hidden />
            {t("cal.drop.book", { name: first, time: hhmm(chosen) })}
          </Button>
        )}
        <Button size="sm" variant="ghost" onClick={onCancel}>
          {t("slot.cancel")}
        </Button>
      </span>
    </PopoverContent>
  );
}

function Legend({ lo, hi }: { lo: number; hi: number }) {
  const t = useT();
  const items = [
    ["var(--color-chart-1)", "cal.legend.booked"],
    ["var(--color-chart-6)", "cal.legend.held"],
    ["var(--color-ink-faint)", "cal.legend.done"],
    ["var(--color-accent-error)", "cal.legend.noShow"],
  ] as const;
  return (
    <ul className="flex flex-wrap items-center gap-x-4 gap-y-1 text-xs text-ink-soft">
      <li className="font-mono text-ink-faint">{t("cal.legend.strip", { from: hhmm(lo), to: hhmm(hi) })}</li>
      {items.map(([color, key]) => (
        <li key={key} className="flex items-center gap-1.5">
          <span aria-hidden className="size-2.5 rounded-xs" style={{ background: color }} />
          {t(key)}
        </li>
      ))}
      <li className="flex items-center gap-1.5">
        <span aria-hidden className="h-px w-4 border-b border-dashed border-primary" />
        {t("cal.legend.free")}
      </li>
    </ul>
  );
}
