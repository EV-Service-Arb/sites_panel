import { Count, cn } from "@evinvest/uikit";

import { type Calendar, dayHead } from "@/entities/calendar";
import { useLocale, useT } from "@/shared/i18n";

import { type Span, workedOn } from "../model/board";

/** "Free this week" (Figma 18a): each day's starts a landing would offer, a bar per start as tall as the workers free at it. */
export function FreeWeek({
  calendar,
  week,
  today,
  hours,
  free,
  onDay,
}: {
  calendar: Calendar;
  week: readonly string[];
  today: string;
  hours: Span;
  /** By local day, the free starts' minutes and who is free at each; null until read. */
  free: ReadonlyMap<string, ReadonlyMap<number, readonly number[]>> | null;
  onDay: (date: string) => void;
}) {
  const t = useT();
  const locale = useLocale();
  const s = calendar.settings;
  const active = calendar.workers.filter((w) => w.active);
  const steps = Array.from({ length: Math.ceil((hours[1] - hours[0]) / s.step_minutes) }, (_, i) => hours[0] + i * s.step_minutes);
  const total = free === null ? null : [...free.values()].reduce((n, d) => n + d.size, 0);
  return (
    <section className="flex flex-col gap-3 rounded-lg border border-border p-4">
      <h2 className="flex items-center justify-between font-mono text-xs uppercase tracking-wide text-ink-soft">
        {t("cal.freeWeek")}
        {total !== null && <Count count={total} label={(n) => t("cal.freeWeek.count", { n })} />}
      </h2>
      <p className="text-xs text-ink-soft">{t("cal.freeWeek.rule", { duration: s.duration_minutes, buffer: s.buffer_minutes, notice: s.notice_minutes })}</p>
      <ul className="flex flex-col gap-1">
        {week.map((d) => {
          const starts = free?.get(d);
          const closed = active.every((w) => workedOn(calendar, w.worker_id, d).length === 0);
          const note = d < today ? t("cal.freeWeek.past") : closed ? t("cal.freeWeek.closed") : starts === undefined ? "" : String(starts.size);
          return (
            <li key={d}>
              <button type="button" className="grid w-full grid-cols-(--grid-free-week) items-center gap-2 rounded-sm text-left text-sm hover:bg-hover" onClick={() => onDay(d)}>
                <span className={cn("whitespace-nowrap", d === today ? "font-semibold text-ink" : "text-ink-soft")}>{dayHead(d, locale)}</span>
                <span aria-hidden className="flex h-4 items-end gap-px">
                  {steps.map((m) => {
                    const n = starts?.get(m)?.length ?? 0;
                    return n === 0 ? (
                      <span key={m} className="h-0.5 min-w-0 flex-1 rounded-full bg-border" />
                    ) : (
                      <span key={m} className="min-w-0 flex-1 rounded-sm bg-positive" style={{ height: `${Math.max(25, (n / active.length) * 100)}%` }} />
                    );
                  })}
                </span>
                <span className="text-right font-mono text-xs text-ink-soft tabular-nums">{note}</span>
              </button>
            </li>
          );
        })}
      </ul>
      <p className="flex gap-3 text-xs text-ink-soft">
        <span className="flex items-center gap-1">
          <span aria-hidden className="h-2.5 w-1 rounded-sm bg-positive" />
          {t("cal.freeWeek.legend.free")}
        </span>
        <span className="flex items-center gap-1">
          <span aria-hidden className="h-0.5 w-2 rounded-full bg-border" />
          {t("cal.freeWeek.legend.taken")}
        </span>
      </p>
    </section>
  );
}
