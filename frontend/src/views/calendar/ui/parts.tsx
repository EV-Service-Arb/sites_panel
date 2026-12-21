import { cn } from "@evinvest/uikit";
import { Hourglass } from "lucide-react";
import type { ReactNode } from "react";

import { type Calendar, addDays, initials, wallOf, workerColor } from "@/entities/calendar";
import type { LeadBooking } from "@/entities/lead";
import { useLocale, useT } from "@/shared/i18n";
import { useNow } from "@/shared/lib/use-now";

/** A worker's initials in their colour's ring. */
export function WorkerAvatar({ calendar, worker, className }: { calendar: Calendar; worker: number; className?: string }) {
  const w = calendar.workers.find((x) => x.worker_id === worker);
  if (w === undefined) throw new Error(`worker ${worker} is not in calendar ${calendar.id}`);
  const color = workerColor(calendar.workers, worker);
  return (
    <span
      aria-hidden
      className={cn("inline-flex size-6.5 flex-none items-center justify-center rounded-full border text-caption font-semibold", className)}
      style={{ borderColor: color, color, background: `color-mix(in oklab, ${color} 16%, transparent)` }}
    >
      {initials(w.name)}
    </span>
  );
}

/** "⧗ 11:02": a hold's minutes and seconds left, ticking. */
export function Countdown({ until, className }: { until: string; className?: string }) {
  const now = useNow(1000);
  const left = Math.max(0, Math.floor((Date.parse(until) - now) / 1000));
  return (
    <span className={cn("inline-flex flex-none items-center gap-1 rounded-sm border border-chart-6/50 bg-chart-6/15 px-1 font-mono text-caption text-chart-6", className)}>
      <Hourglass aria-hidden className="size-3" />
      {left < 3600 ? `${Math.floor(left / 60)}:${String(left % 60).padStart(2, "0")}` : waitText(left * 1000)}
    </span>
  );
}

export type Tone = "neutral" | "error" | "warn" | "info" | "trace" | "positive";

const TONE: Record<Tone, string> = {
  neutral: "border-border text-ink-mid",
  error: "border-tint-error-edge text-accent-error",
  warn: "border-tint-warn-edge text-accent-warn",
  info: "border-tint-info-edge text-accent-info-ink",
  trace: "border-dashed border-chart-6/60 text-chart-6",
  positive: "border-tint-positive-edge text-positive-ink",
};

/** "1 no-show": a count of the board's in a tinted frame. */
export function Tag({ tone, children, className }: { tone: Tone; children: ReactNode; className?: string }) {
  return <span className={cn("inline-flex items-center gap-1 rounded-sm border px-1.5 py-px text-xs whitespace-nowrap", TONE[tone], className)}>{children}</span>;
}

/** "6m", "2h 10m": a wait as the rails count it. */
export function waitText(ms: number): string {
  const m = Math.max(0, Math.floor(ms / 60_000));
  return m < 60 ? `${m}m` : `${Math.floor(m / 60)}h ${String(m % 60).padStart(2, "0")}m`;
}

/** "wants today, ASAP", "wants Tue morning", "no preference": the visitor's wish, from the calendar's today. */
export function useWish(b: LeadBooking, tz: string): string {
  const t = useT();
  const locale = useLocale();
  const today = wallOf(useNow(), tz).date;
  const day = b.preferred_date;
  const dayWord =
    day === null
      ? null
      : day === today
        ? t("cal.wish.today")
        : day === addDays(today, 1)
          ? t("cal.wish.tomorrow")
          : new Date(`${day}T00:00:00Z`).toLocaleDateString(locale, { weekday: "short", ...(day > addDays(today, 6) ? { day: "numeric", month: "short" } : {}), timeZone: "UTC" });
  const part = b.preferred_part === null ? null : t(`booking.part.${b.preferred_part}`);
  if (dayWord === null && part === null) return t("cal.wish.none");
  return t("cal.wish", { wish: [dayWord, part].filter(Boolean).join(" ") });
}
