import { cn } from "@evinvest/uikit";

import type { RoutingStanding, WorkerStanding } from "@/shared/api/schema";
import { useLocale, useT } from "@/shared/i18n";
import { formatCents } from "@/shared/lib/format";

import { pct } from "../lib/why";

/** What a worker's record says beyond their ev, against the calendar's: the random share's read against the rest, no-shows, done unpaid; reviews and disputes once their tracks journal them. */
export function Signals({ w, standing, layout }: { w: WorkerStanding; standing: RoutingStanding; layout: "tiles" | "rows" }) {
  const t = useT();
  const locale = useLocale();
  const currency = standing.routing.currency;
  const none = t("routing.signals.none");
  const per = (value: number, n: number) => (n === 0 ? none : formatCents(Math.round(value / n), currency, locale));
  const rate = (ppm: number | null) => (ppm === null ? none : pct(ppm, locale));
  const perWorker = standing.done_unpaid_per_worker_milli === null ? none : (standing.done_unpaid_per_worker_milli / 1000).toFixed(1);
  const exploited = w.assignments - w.explored_assignments;
  const items: { label: string; value: string; hint: string; cal?: string; warn?: boolean; coming?: boolean }[] = [
    { label: t("routing.signals.explored"), value: per(w.explored_value, w.explored_assignments), hint: t("routing.signals.explored.hint", { n: w.explored_assignments }) },
    { label: t("routing.signals.exploited"), value: per(w.value - w.explored_value, exploited), hint: t("routing.signals.exploited.hint", { n: exploited }) },
    {
      label: t("routing.signals.noShow"),
      value: rate(w.rates.no_show_ppm),
      hint: t("routing.signals.noShow.hint", { n: w.no_show, of: w.assignments }),
      cal: t("routing.signals.cal", { v: rate(standing.rates.no_show_ppm) }),
      warn: w.no_show > 0,
    },
    { label: t("routing.signals.doneUnpaid"), value: String(w.done_unpaid), hint: t("routing.signals.doneUnpaid.hint"), cal: t("routing.signals.calPerWorker", { v: perWorker }), warn: w.done_unpaid > 0 },
    { label: t("routing.signals.reviews"), value: t("routing.signals.coming"), hint: t("routing.signals.reviews.hint"), coming: true },
    { label: t("routing.signals.disputes"), value: t("routing.signals.coming"), hint: t("routing.signals.disputes.hint"), coming: true },
  ];
  if (layout === "rows")
    return (
      <dl className="flex flex-col">
        {items.map((s) => (
          <div key={s.label} className="flex items-start justify-between gap-3 border-b border-border-subtle py-2.5 last:border-b-0">
            <span className="flex flex-col">
              <dt className="text-sm text-ink">{s.label}</dt>
              <span className="text-xs text-ink-faint">{s.hint}</span>
            </span>
            <span className="flex flex-col items-end">
              <dd className={cn("font-mono text-sm", s.coming ? "text-ink-faint" : s.warn ? "text-accent-warn" : "text-ink")}>{s.value}</dd>
              {s.cal !== undefined && <span className="font-mono text-xs text-ink-faint">{s.cal}</span>}
            </span>
          </div>
        ))}
      </dl>
    );
  return (
    <div className="grid grid-cols-2 gap-2 md:grid-cols-3 xl:grid-cols-6">
      {items.map((s) => (
        <div key={s.label} className={cn("flex flex-col gap-1 rounded-md p-3", s.coming ? "border border-dashed border-border" : "bg-muted")}>
          <span className="text-xs text-ink-soft">{s.label}</span>
          <span className={cn("font-mono text-lg", s.coming ? "text-ink-faint" : s.warn ? "text-accent-warn" : "text-ink")}>{s.value}</span>
          <span className="text-xs text-ink-faint">{s.cal === undefined ? s.hint : `${s.cal} · ${s.hint}`}</span>
        </div>
      ))}
    </div>
  );
}
