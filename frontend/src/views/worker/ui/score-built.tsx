import { cn } from "@evinvest/uikit";

import { cents } from "@/entities/routing";
import type { RoutingStanding, WorkerStanding } from "@/shared/api/schema";
import { useLocale, useT } from "@/shared/i18n";
import { formatCents } from "@/shared/lib/format";

/** The score as its terms (Figma W1): the calendar's mean, the edge the worker's own record adds, ev, the priority's cut, the score. */
export function ScoreBuilt({ standing, w, compact }: { standing: RoutingStanding; w: WorkerStanding; compact: boolean }) {
  const t = useT();
  const locale = useLocale();
  const cur = standing.routing.currency;
  const mean = standing.mean_millicents ?? 0;
  const prio = standing.markers.findLast((m) => m.worker_id === w.worker_id && m.changed === "priority");
  const ev = w.ev_millicents;
  const score = w.score_millicents;
  const scale = Math.max(1, mean, ev, score) * 1.04;
  const at = (mc: number) => `${(mc / scale) * 100}%`;
  const span = (a: number, b: number) => ({ left: at(Math.min(a, b)), width: at(Math.abs(b - a)) });
  const money = (mc: number) => formatCents(cents(mc), cur, locale);
  const signed = (mc: number) => `${mc >= 0 ? "+" : "−"}${money(Math.abs(mc))}`;
  const x = (w.priority_bp / 10_000).toFixed(2);
  const rows = [
    { label: t("worker.built.mean"), short: t("worker.built.mean.short"), hint: t("worker.built.mean.hint"), bar: <span className="absolute inset-y-0 rounded-xs bg-ink-faint" style={span(0, mean)} />, value: money(mean), tone: "text-ink" },
    {
      label: t("worker.built.edge"),
      short: t("worker.built.edge.short"),
      hint:
        w.measured_millicents === null
          ? t("worker.built.edge.none", { k: standing.routing.prior_assignments })
          : t("worker.built.edge.hint", { m: money(w.measured_millicents), n: w.assignments, k: standing.routing.prior_assignments, w: (w.own_ppm / 1_000_000).toFixed(2) }),
      bar: <span className={cn("absolute inset-y-0 rounded-xs", ev >= mean ? "bg-positive" : "bg-accent-warn")} style={span(mean, ev)} />,
      value: signed(ev - mean),
      tone: ev >= mean ? "text-positive-ink" : "text-accent-warn",
    },
    { label: t("worker.built.ev"), short: null, hint: null, bar: <span className="absolute inset-y-0 rounded-xs bg-ink-mid" style={span(0, ev)} />, value: money(ev), tone: "text-ink font-semibold" },
    {
      label: t("worker.built.prio", { x }),
      short: `× ${x}`,
      hint: prio === undefined ? t("worker.built.prio.hint") : t("worker.built.prio.set", { by: prio.by, at: new Date(prio.at).toLocaleDateString(locale, { day: "numeric", month: "short" }) }),
      bar: <span className="absolute inset-y-0 rounded-xs border border-dashed border-accent-info-ink" style={span(ev, score)} />,
      value: signed(score - ev),
      tone: "text-accent-info-ink",
    },
    { label: t("worker.built.score"), short: t("worker.built.score.short"), hint: t("worker.built.score.hint"), bar: <span className="absolute inset-y-0 rounded-xs bg-ink" style={span(0, score)} />, value: money(score), tone: "text-ink font-semibold" },
  ];
  return (
    <section className="flex flex-col gap-1 rounded-lg border border-border bg-card p-4">
      <header className="flex items-baseline justify-between font-mono text-xs">
        <span className="font-medium tracking-wide text-ink-soft uppercase">{t("worker.built")}</span>
        {!compact && <span className="text-ink-faint">{t("worker.built.unit", { cur })}</span>}
      </header>
      {(compact ? rows.filter((r) => r.short !== null) : rows).map((r) => (
        <div key={r.label} className={cn("grid items-center gap-3 border-b border-border-subtle last:border-b-0", compact ? "grid-cols-(--grid-score-built-phone) py-1.5" : "grid-cols-(--grid-score-built) py-2.5")}>
          <span className="flex flex-col">
            <span className={cn("text-ink", compact ? "text-xs" : "text-sm")}>{compact ? r.short : r.label}</span>
            {!compact && r.hint !== null && <span className="text-xs text-ink-faint">{r.hint}</span>}
          </span>
          <span className="relative block h-2.5">
            {r.bar}
            {mean > 0 && <span className="absolute -inset-y-1 w-px bg-ink-faint" style={{ left: at(mean) }} />}
          </span>
          <span className={cn("text-right font-mono text-sm", r.tone)}>{r.value}</span>
        </div>
      ))}
      {!compact && w.assignments > 0 && (
        <p className="pt-2 text-xs text-ink-faint">{t("worker.built.foot", { m: w.measured_millicents === null ? "—" : money(w.measured_millicents), v: formatCents(w.value, cur, locale), n: w.assignments })}</p>
      )}
    </section>
  );
}
