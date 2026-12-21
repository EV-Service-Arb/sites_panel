import { Button, cn } from "@evinvest/uikit";
import { ChevronRight } from "lucide-react";
import { useId, useState } from "react";

import { type Appointment, type Calendar, addDays, hhmm, instantAt, shortName, wallOf } from "@/entities/calendar";
import { contactOf } from "@/entities/lead";
import { useLocale, useT } from "@/shared/i18n";
import { DayPicker } from "@/shared/ui/day-picker";

import { spanOf, workedOn } from "../model/board";
import { type Placing, type Target, type Verdict, freeStarts, verdictOf } from "../model/rules";
import { WorkerAvatar } from "./parts";

export interface StartsPickerProps {
  calendar: Calendar;
  appointments: readonly Appointment[];
  placing: Placing;
  now: number;
  onPick: (at: Target, verdict: Verdict) => void;
  /** Only this day, no tabs: the map's "closest free starts today". */
  only?: string;
}

/**
 * The starts a lead fits (Figma P2): each worker's first free start of a day, then the earlier ones the operator may
 * still give (inside a buffer, past the hours) — each an ask. A move offers the same.
 */
export function StartsPicker({ calendar, appointments, placing, now, onPick, only }: StartsPickerProps) {
  const t = useT();
  const locale = useLocale();
  const id = useId();
  const tz = calendar.time_zone;
  const today = wallOf(now, tz).date;
  const [day, setDay] = useState(only ?? today);
  const tabs = [today, addDays(today, 1), addDays(today, 2)];
  const soonest = now + calendar.settings.notice_minutes * 60_000;
  const workers = calendar.workers.filter((w) => w.active);
  const fits = workers.flatMap((w) => {
    const m = freeStarts(calendar, appointments, placing, w.worker_id, day, now)[0];
    return m === undefined ? [] : [{ w, m }];
  });
  const earlier = workers.filter((w) => workedOn(calendar, w.worker_id, day).length > 0).flatMap((w) => {
    const first = fits.find((f) => f.w.worker_id === w.worker_id)?.m ?? 24 * 60;
    for (let m = 0; m < first; m += calendar.settings.step_minutes) {
      const at = instantAt(tz, day, m);
      if (at === null || Date.parse(at) < soonest) continue;
      const v = verdictOf(calendar, appointments, placing, { worker: w.worker_id, date: day, minutes: m }, now);
      if (v.kind === "ask" && v.asks.every((a) => a.kind === "buffer" || a.kind === "hours")) return [{ w, m, v }];
    }
    return [];
  });
  const before = (worker: number, m: number) => {
    const prev = appointments
      .filter((a) => a.booking.worker_id === worker && a.booking.start_at !== null && a.booking.status !== "canceled")
      .map((a) => spanOf(a, calendar))
      .filter((s) => s.date === day && s.to <= m)
      .sort((a, b) => b.to - a.to)[0];
    if (prev === undefined) return t("cal.starts.first");
    const c = contactOf(prev.appt.pii);
    return t("cal.starts.after", { name: c.name === null ? prev.appt.lead_id : shortName(c.name) });
  };
  const Row = ({ w, m, v, ask }: { w: (typeof workers)[number]; m: number; v: Verdict; ask: string | null }) => (
    <button
      type="button"
      onClick={() => onPick({ worker: w.worker_id, date: day, minutes: m }, v)}
      className={cn("flex w-full items-center gap-3 rounded-md border px-3 py-2.5 text-left hover:bg-hover", ask === null ? "border-border bg-card" : "border-dashed border-tint-warn-edge")}
    >
      <WorkerAvatar calendar={calendar} worker={w.worker_id} />
      <span className="flex min-w-0 flex-1 flex-col">
        <span className="text-sm font-medium text-ink">
          {w.name.split(" ")[0]} · {hhmm(m)}
        </span>
        <span className={cn("truncate text-xs", ask === null ? "text-ink-soft" : "text-accent-warn")}>{ask ?? before(w.worker_id, m)}</span>
      </span>
      <ChevronRight aria-hidden className="size-4 text-ink-faint" />
    </button>
  );
  return (
    <div className="flex flex-col gap-3">
      {only === undefined && (
        <div className="flex flex-wrap items-center gap-1.5">
          {tabs.map((d, i) => (
            <Button key={d} size="sm" variant={day === d ? "primary" : "ghost"} onClick={() => setDay(d)}>
              {i === 0 ? t("cal.today") : new Date(`${d}T00:00:00Z`).toLocaleDateString(locale, { weekday: "short", day: "numeric", timeZone: "UTC" })}
            </Button>
          ))}
          <DayPicker id={`${id}-day`} value={tabs.includes(day) ? "" : day} onChange={setDay} placeholder={t("cal.starts.pickDay")} labels={{ previous: t("pricing.calendar.previous"), next: t("pricing.calendar.next") }} min={today} />
        </div>
      )}
      <span className="flex justify-between font-mono text-caption tracking-wide text-ink-faint uppercase">
        {t("cal.starts.fit")}
        <span className="normal-case">{t("cal.starts.order")}</span>
      </span>
      {fits.length === 0 && <p className="text-sm text-ink-soft">{t("cal.starts.none")}</p>}
      {fits
        .sort((a, b) => a.m - b.m)
        .map(({ w, m }) => (
          <Row key={w.worker_id} w={w} m={m} v={{ kind: "fits" }} ask={null} />
        ))}
      {earlier.length > 0 && (
        <>
          <span className="font-mono text-caption tracking-wide text-ink-faint uppercase">{t("cal.starts.earlier")}</span>
          {earlier.map(({ w, m, v }) => (
            <Row key={w.worker_id} w={w} m={m} v={v} ask={v.kind === "ask" ? v.asks.map((a) => t(`cal.ghost.${a.kind}`)).join(" · ") : null} />
          ))}
        </>
      )}
    </div>
  );
}
