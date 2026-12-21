import { type Calendar } from "@/entities/calendar";
import { cents, markerValues } from "@/entities/routing";
import type { RoutingStanding, WorkerPicks, WorkerStanding } from "@/shared/api/schema";
import { useLocale, useT } from "@/shared/i18n";
import { formatCents } from "@/shared/lib/format";

const W = 640;
const H = 140;

/** Their ev and score at each pick they were a candidate of over the window, the calendar's mean now, their own changes marked. */
export function EvChart({ calendar, standing, w, picks }: { calendar: Calendar; standing: RoutingStanding; w: WorkerStanding; picks: WorkerPicks }) {
  const t = useT();
  const locale = useLocale();
  const s = picks.series;
  const from = Date.parse(standing.counted_from);
  const to = Date.parse(standing.counted_to);
  const mean = standing.mean_millicents;
  const ys = [...s.flatMap((p) => [p.ev_millicents, p.score_millicents, ...(p.measured_millicents === null ? [] : [p.measured_millicents])]), ...(mean === null ? [] : [mean])];
  const lo = Math.min(...ys) * 0.9;
  const hi = Math.max(...ys) * 1.08;
  const x = (iso: string) => ((Date.parse(iso) - from) / Math.max(1, to - from)) * W;
  const y = (mc: number) => H - ((mc - lo) / Math.max(1, hi - lo)) * H;
  const line = (k: "ev_millicents" | "score_millicents" | "measured_millicents") => {
    let d = "";
    let up = true;
    for (const p of s) {
      const v = p[k];
      if (v === null) up = true;
      else {
        d += `${up ? "M" : "L"}${x(p.at).toFixed(1)},${y(v).toFixed(1)} `;
        up = false;
      }
    }
    return d;
  };
  const marks = standing.markers.filter((m) => m.worker_id === w.worker_id);
  const ticks = [lo, (lo + hi) / 2, hi];
  return (
    <section className="flex flex-col gap-3 rounded-lg border border-border bg-card p-4">
      <header className="flex flex-wrap items-center justify-between gap-3 font-mono text-xs">
        <span className="flex items-baseline gap-2">
          <span className="font-medium tracking-wide text-ink-soft uppercase">{t("worker.ev")}</span>
          <span className="text-ink-faint">{t("worker.ev.note")}</span>
        </span>
        <span className="flex items-center gap-3 text-ink-soft">
          <Key className="bg-primary-ink" label={t("worker.ev.worker")} />
          <Key className="bg-ink-soft" label={t("worker.ev.measured")} />
          <Key className="border-t border-dashed border-accent-info-ink" label={t("worker.ev.score")} />
          <Key className="border-t border-dashed border-ink-faint" label={t("worker.ev.mean")} />
        </span>
      </header>
      {s.length === 0 ? (
        <p className="text-sm text-ink-soft">{t("worker.ev.none")}</p>
      ) : (
        <div className="flex gap-2">
          <svg viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" className="h-36 min-w-0 flex-1" role="img" aria-label={t("worker.ev")}>
            {mean !== null && <line x1={0} x2={W} y1={y(mean)} y2={y(mean)} stroke="var(--color-ink-faint)" strokeDasharray="4 4" vectorEffect="non-scaling-stroke" />}
            {marks.map((m) => (
              <line key={m.at + m.changed} x1={x(m.at)} x2={x(m.at)} y1={0} y2={H} stroke="var(--color-ink-soft)" vectorEffect="non-scaling-stroke" />
            ))}
            <path d={line("measured_millicents")} fill="none" stroke="var(--color-ink-soft)" strokeWidth={1.5} vectorEffect="non-scaling-stroke" />
            <path d={line("score_millicents")} fill="none" stroke="var(--color-accent-info-ink)" strokeDasharray="5 4" strokeWidth={1.5} vectorEffect="non-scaling-stroke" />
            <path d={line("ev_millicents")} fill="none" stroke="var(--color-primary-ink)" strokeWidth={2} vectorEffect="non-scaling-stroke" />
          </svg>
          <span className="flex flex-col-reverse justify-between font-mono text-caption text-ink-faint">
            {ticks.map((v) => (
              <span key={v}>{formatCents(cents(v), standing.routing.currency, locale)}</span>
            ))}
          </span>
        </div>
      )}
      {marks.length > 0 && <span className="text-xs text-ink-soft">{marks.map((m) => `${new Date(m.at).toLocaleDateString(locale, { day: "numeric", month: "short", timeZone: calendar.time_zone })}: ${t(`routing.marker.${m.changed}`, { name: w.name, ...markerValues(m, locale) })} (${m.by})`).join(" · ")}</span>}
    </section>
  );
}

function Key({ className, label }: { className: string; label: string }) {
  return (
    <span className="flex items-center gap-1.5">
      <span aria-hidden className={`h-0.5 w-4 ${className}`} />
      {label}
    </span>
  );
}
