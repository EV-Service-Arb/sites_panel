import { type Calendar, wallOf, workerColor } from "@/entities/calendar";
import type { RoutingMarker, RoutingStanding, WorkerStanding } from "@/shared/api/schema";
import { markerValues, pct } from "@/entities/routing";
import { useLocale, useT } from "@/shared/i18n";

const W = 240;
const H = 90;

/** Per worker, each week of the window: what they received against what the picks implied (± σ), and where a change moved it. */
export function WeeklyShares({ calendar, standing }: { calendar: Calendar; standing: RoutingStanding }) {
  const t = useT();
  const shown = standing.workers.filter((w) => w.active);
  const weeks = shown[0]?.weeks.map((w) => w.week) ?? [];
  const picks = weeks.map((_, i) => standing.workers.reduce((s, w) => s + (w.weeks[i]?.received ?? 0), 0));
  const weekOf = (m: RoutingMarker) => {
    const day = wallOf(m.at, calendar.time_zone).date;
    return weeks.findLastIndex((w) => w <= day);
  };
  return (
    <section className="@container flex flex-col gap-3 rounded-lg border border-border bg-card p-4">
      <header className="flex flex-wrap items-center justify-between gap-3">
        <h2 className="flex items-baseline gap-2 font-mono text-xs">
          <span className="font-medium tracking-wide text-ink-soft uppercase">{t("routing.weeks")}</span>
          <span className="text-ink-faint">{t("routing.weeks.note", { n: weeks.length })}</span>
        </h2>
        <span className="flex items-center gap-3 font-mono text-xs text-ink-soft">
          <span className="flex items-center gap-1.5">
            <span aria-hidden className="size-2 rounded-xs bg-ink-mid" />
            {t("routing.weeks.received")}
          </span>
          <span className="flex items-center gap-1.5">
            <span aria-hidden className="h-0.5 w-3 bg-ink" />
            {t("routing.weeks.implied")}
          </span>
          <span className="flex items-center gap-1.5">
            <span aria-hidden className="h-3 w-px bg-accent-info-ink" />
            {t("routing.weeks.marker")}
          </span>
        </span>
      </header>
      {standing.picks === 0 ? (
        <p className="text-sm text-ink-soft">{t("routing.weeks.none")}</p>
      ) : (
        <div className="grid grid-cols-2 gap-4 @xl:grid-cols-4">
          {shown.map((w) => {
            const marks = standing.markers.filter((m) => m.worker_id === null || m.worker_id === w.worker_id || m.changed === "joined");
            return <Worker key={w.worker_id} calendar={calendar} w={w} picks={picks} total={standing.picks} marks={marks.map((m) => ({ m, i: weekOf(m) })).filter((x) => x.i >= 0)} />;
          })}
        </div>
      )}
    </section>
  );
}

function Worker({ calendar, w, picks, total, marks }: { calendar: Calendar; w: WorkerStanding; picks: number[]; total: number; marks: { m: RoutingMarker; i: number }[] }) {
  const t = useT();
  const locale = useLocale();
  const share = (v: number, of: number) => (of === 0 ? 0 : v / of);
  const weeks = w.weeks.map((k, i) => {
    const of = picks[i] ?? 0;
    return { week: k.week, received: share(k.received, of), implied: share(k.implied_ppm / 1e6, of), sigma: share(Math.sqrt(k.variance_ppm / 1e6), of) };
  });
  const caption = `${pct(share(w.shares.received, total) * 1e6, locale)} / ${pct(share(w.shares.implied_ppm / 1e6, total) * 1e6, locale)}`;
  const color = workerColor(calendar.workers, w.worker_id);
  const n = w.weeks.length;
  const top = Math.max(0.01, ...weeks.flatMap((k) => [k.received, k.implied + k.sigma])) * 1.1;
  const y = (v: number) => H - (Math.max(0, v) / top) * H;
  const slot = W / Math.max(1, n);
  const last = marks.at(-1);
  const name = (id: number | null) => {
    if (id === null) return "";
    const m = calendar.workers.find((x) => x.worker_id === id);
    if (m === undefined) throw new Error(`a marker of worker ${id}, not of calendar ${calendar.id}`);
    return m.name;
  };
  return (
    <figure className="flex flex-col gap-1.5">
      <figcaption className="flex flex-col text-sm">
        <span className="flex min-w-0 items-center gap-2 text-ink">
          <span aria-hidden className="size-2 flex-none rounded-full" style={{ background: color }} />
          <span className="truncate">{w.name}</span>
        </span>
        <span className="font-mono text-xs text-ink-soft">{caption}</span>
      </figcaption>
      <svg viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" className="h-24 w-full" role="img" aria-label={`${w.name}: ${caption}`}>
        {weeks.map(({ week, received, implied, sigma }, i) => {
          return (
            <g key={week}>
              <rect x={i * slot + 1} width={slot - 2} y={y(implied + sigma)} height={Math.max(0, y(implied - sigma) - y(implied + sigma))} fill="var(--color-ink-faint)" opacity={0.25} />
              <rect x={i * slot + slot * 0.18} width={slot * 0.64} y={y(received)} height={H - y(received)} fill={color} opacity={0.85} />
              <line x1={i * slot} x2={(i + 1) * slot} y1={y(implied)} y2={y(implied)} stroke="var(--color-ink)" strokeWidth={1.5} vectorEffect="non-scaling-stroke" />
            </g>
          );
        })}
        {marks.map(({ m, i }) => (
          <line key={m.at + m.changed} x1={i * slot} x2={i * slot} y1={0} y2={H} stroke="var(--color-accent-info-ink)" strokeWidth={1} vectorEffect="non-scaling-stroke" />
        ))}
      </svg>
      <span className="flex justify-between font-mono text-caption text-ink-faint">
        <span>w1</span>
        <span>w{n}</span>
      </span>
      {last !== undefined && (
        <span className="truncate text-xs text-accent-info-ink" title={last.m.by}>
          {t("routing.marker.at", { w: last.i + 1, what: t(`routing.marker.${last.m.changed}`, { name: name(last.m.worker_id), ...markerValues(last.m, locale) }) })}
        </span>
      )}
    </figure>
  );
}
