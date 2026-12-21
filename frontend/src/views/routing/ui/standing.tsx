import { Fragment, useState } from "react";
import { cn } from "@evinvest/uikit";

import { type Calendar, workerColor } from "@/entities/calendar";
import { Signals, cents } from "@/entities/routing";
import { PriorityPopover } from "@/features/edit-member";
import type { RoutingStanding, WorkerStanding } from "@/shared/api/schema";
import { useLocale, useT } from "@/shared/i18n";
import { formatCents } from "@/shared/lib/format";
import { hrefOf } from "@/shared/lib/router";
import { DESKTOP_QUERY, useMediaQuery } from "@/shared/lib/use-media-query";

import type { Request } from "./next-request";

/** Each member as routing ranks them now (Figma R1 standing): ev against the calendar's mean, the priority's cut, the score, received against implied. */
export function Standing({ calendar, standing, request, onSaved }: { calendar: Calendar; standing: RoutingStanding; request: Request | null; onSaved: () => void }) {
  const t = useT();
  const locale = useLocale();
  const isDesktop = useMediaQuery(DESKTOP_QUERY);
  const [open, setOpen] = useState<number | null>(null);
  const ws = standing.workers;
  const mean = standing.mean_millicents;
  const scale = Math.max(1, ...ws.flatMap((w) => [w.ev_millicents, w.score_millicents]), mean ?? 0) * 1.08;
  const recvScale = Math.max(1, ...ws.flatMap((w) => [w.shares.received, w.shares.implied_ppm / 1e6 + Math.sqrt(w.shares.variance_ppm / 1e6)])) * 1.1;
  const bar = (w: WorkerStanding) => <EvBar w={w} mean={mean} scale={scale} color={workerColor(calendar.workers, w.worker_id)} />;
  const recv = (w: WorkerStanding) => <Received w={w} scale={recvScale} color={workerColor(calendar.workers, w.worker_id)} />;
  const prio = (w: WorkerStanding) => {
    const member = calendar.workers.find((m) => m.worker_id === w.worker_id);
    if (member === undefined) throw new Error(`worker ${w.worker_id} stands in calendar ${calendar.id} without being in it`);
    const label = `×${(w.priority_bp / 10_000).toFixed(2)}`;
    const chip = (
      <button type="button" aria-label={t("routing.prio.open", { name: w.name })} disabled={!calendar.can_edit} className={cn("rounded-sm border px-1.5 py-0.5 font-mono text-xs", w.priority_bp === 10_000 ? "border-border-strong text-ink-mid" : "border-accent-info-ink text-accent-info-ink", calendar.can_edit && "hover:bg-hover")}>
        {label}
      </button>
    );
    return calendar.can_edit ? (
      <PriorityPopover calendar={calendar} member={member} request={request} currency={standing.routing.currency} onSaved={onSaved}>
        {chip}
      </PriorityPopover>
    ) : (
      chip
    );
  };
  const routed = ws.filter((w) => w.active).length;

  if (!isDesktop)
    return (
      <div className="flex flex-col gap-3">
        {ws.map((w) => (
          <a key={w.worker_id} href={hrefOf({ view: "worker", params: { calendar: calendar.id, worker: w.worker_id } })} className={cn("flex flex-col gap-2 rounded-lg border border-border bg-card p-4", !w.active && "opacity-50")}>
            <span className="flex items-center justify-between gap-2">
              <span className="flex items-center gap-2 text-ink">
                <span className="font-mono text-xs text-ink-faint">{w.rank ?? "–"}</span>
                <Dot calendar={calendar} id={w.worker_id} />
                {w.name}
              </span>
              <Money mc={w.score_millicents} currency={standing.routing.currency} className="text-lg font-semibold" />
            </span>
            {bar(w)}
            <span className="flex items-center justify-between gap-2 text-xs text-ink-soft">
              <span>{w.active ? `n ${w.assignments} · ${coversText(w, t)}` : `${t("routing.worker.inactive")} · ${coversText(w, t)}`}</span>
              <span className="flex items-center gap-2 font-mono">
                <span onClick={(e) => e.preventDefault()}>{prio(w)}</span>
                {w.active && t("routing.recv.phone", { r: w.shares.received, i: (w.shares.implied_ppm / 1e6).toFixed(1) })}
              </span>
            </span>
          </a>
        ))}
      </div>
    );

  return (
    <section className="flex flex-col rounded-lg border border-border bg-card">
      <header className="flex items-center justify-between gap-3 px-4 py-3">
        <span className="flex items-baseline gap-2 font-mono text-xs">
          <span className="font-medium tracking-wide text-ink-soft uppercase">{t("routing.standing")}</span>
          <span className="text-ink-faint">{t("routing.standing.note", { routed, inactive: ws.length - routed })}</span>
        </span>
        <span className="flex items-center gap-3 font-mono text-xs text-ink-soft">
          <Legend swatch="h-2 w-5 rounded-xs bg-ink-mid" label={t("routing.legend.measured")} />
          <Legend swatch="h-2 w-5 rounded-xs bg-ink-faint" label={mean === null ? t("routing.legend.priorNone") : t("routing.legend.prior", { mean: formatCents(cents(mean), standing.routing.currency, locale), k: standing.routing.prior_assignments })} />
          <Legend swatch="h-2 w-5 rounded-xs border border-dashed border-accent-info-ink" label={t("routing.legend.cut")} />
          <Legend swatch="h-3 w-0.5 bg-ink" label={t("routing.legend.score")} />
          <Legend swatch="h-3 w-px bg-ink-faint" label={t("routing.legend.mean")} />
        </span>
      </header>
      <div role="table" className="overflow-x-auto text-sm">
        <div role="row" className="grid grid-cols-(--grid-routing-standing) items-center gap-2 border-y border-border-subtle px-4 py-2 font-mono text-caption tracking-wide text-ink-faint uppercase">
          <span role="columnheader">{t("routing.col.rank")}</span>
          <span role="columnheader">{t("routing.col.worker")}</span>
          <span role="columnheader">{t("routing.col.covers")}</span>
          <span role="columnheader">{t("routing.col.bar")}</span>
          <span role="columnheader" className="text-right">{t("routing.col.ev")}</span>
          <span role="columnheader" className="text-center">× prio</span>
          <span role="columnheader" className="text-right">{t("routing.col.score")}</span>
          <span role="columnheader">{t("routing.col.recv")}</span>
        </div>
        {ws.map((w) => (
          <Fragment key={w.worker_id}>
            <div role="row" className={cn("grid grid-cols-(--grid-routing-standing) items-center gap-2 border-b border-border-subtle px-4 py-3", open === w.worker_id && "bg-active", !w.active && "opacity-50")}>
              <span role="cell" className="font-mono text-ink-soft">{w.rank ?? "–"}</span>
              <span role="cell" className="flex min-w-0 flex-col">
                <a href={hrefOf({ view: "worker", params: { calendar: calendar.id, worker: w.worker_id } })} className="flex min-w-0 items-center gap-2 text-ink hover:underline">
                  <Dot calendar={calendar} id={w.worker_id} />
                  <span className="truncate">{w.name}</span>
                </a>
                <button type="button" aria-expanded={open === w.worker_id} aria-label={t("routing.expand", { name: w.name })} onClick={() => setOpen(open === w.worker_id ? null : w.worker_id)} className="text-left text-xs text-ink-soft hover:text-ink">
                  {w.active ? t("routing.worker.line", { n: w.assignments, e: w.explored_assignments }) : t("routing.worker.inactive")}
                  {w.active && w.own_ppm < 500_000 && <span className="text-accent-warn"> · {t("routing.worker.mostlyPrior")}</span>}
                </button>
              </span>
              <span role="cell" className="flex min-w-0 flex-col font-mono text-xs">
                <span className="text-ink-mid">{coversText(w, t)}</span>
                {w.coverage !== "all" && <span className="truncate text-ink-faint">{w.coverage.join(" · ")}</span>}
              </span>
              <span role="cell">{bar(w)}</span>
              <Money role="cell" mc={w.ev_millicents} currency={standing.routing.currency} className="text-right text-ink-mid" />
              <span role="cell" className="text-center">{prio(w)}</span>
              <Money role="cell" mc={w.score_millicents} currency={standing.routing.currency} className={cn("text-right font-semibold", w.active ? "text-ink" : "text-ink-faint")} />
              <span role="cell">{w.active ? recv(w) : <span className="font-mono text-ink-faint">—</span>}</span>
            </div>
            {open === w.worker_id && (
              <div className="border-b border-border-subtle bg-active px-4 py-3">
                <Signals w={w} standing={standing} layout="tiles" />
              </div>
            )}
          </Fragment>
        ))}
      </div>
    </section>
  );
}

function coversText(w: WorkerStanding, t: ReturnType<typeof useT>): string {
  return w.coverage === "all" ? t("routing.covers.all") : t("routing.covers.codes", { n: w.coverage.length });
}

function Dot({ calendar, id }: { calendar: Calendar; id: number }) {
  return <span aria-hidden className="size-2 flex-none rounded-full" style={{ background: workerColor(calendar.workers, id) }} />;
}

function Legend({ swatch, label }: { swatch: string; label: string }) {
  return (
    <span className="flex items-center gap-1.5">
      <span aria-hidden className={swatch} />
      {label}
    </span>
  );
}

function Money({ mc, currency, className, role }: { mc: number; currency: string; className?: string; role?: string }) {
  const locale = useLocale();
  return (
    <span role={role} className={cn("font-mono", className)}>
      {formatCents(cents(mc), currency, locale)}
    </span>
  );
}

/** Ev as a bar split by weight into the worker's own record and the calendar's mean, the priority's cut (or raise) dashed beyond it to the score's tick, the calendar's mean a faint tick. */
function EvBar({ w, mean, scale, color }: { w: WorkerStanding; mean: number | null; scale: number; color: string }) {
  const at = (mc: number) => `${(mc / scale) * 100}%`;
  const low = Math.min(w.ev_millicents, w.score_millicents);
  const high = Math.max(w.ev_millicents, w.score_millicents);
  const own = (low * w.own_ppm) / 1_000_000;
  return (
    <span className="relative block h-2.5 w-full">
      <span className={cn("absolute inset-y-0 left-0 rounded-l-xs", w.active ? "bg-ink-mid" : "bg-ink-faint")} style={{ width: at(own) }} />
      <span className="absolute inset-y-0 rounded-r-xs bg-ink-faint" style={{ left: at(own), width: at(low - own) }} />
      {high > low && <span className="absolute inset-y-0 rounded-xs border border-dashed border-accent-info-ink" style={{ left: at(low), width: `${((high - low) / scale) * 100}%` }} />}
      {mean !== null && <span className="absolute -inset-y-1 w-px bg-ink-faint" style={{ left: at(mean) }} />}
      <span className="absolute -inset-y-1 w-0.5" style={{ left: at(w.score_millicents), background: w.active ? "var(--color-ink)" : color }} />
    </span>
  );
}

/** Received against implied over the window's picks: the band implied ± σ, implied a tick, received a dot in the worker's colour. */
function Received({ w, scale, color }: { w: WorkerStanding; scale: number; color: string }) {
  const t = useT();
  const implied = w.shares.implied_ppm / 1e6;
  const sigma = Math.sqrt(w.shares.variance_ppm / 1e6);
  const at = (v: number) => `${(Math.max(0, v) / scale) * 100}%`;
  return (
    <span className="flex items-center gap-2">
      <span className="relative block h-3 flex-1">
        <span className="absolute inset-x-0 top-1/2 h-px bg-border" />
        <span className="absolute inset-y-0.5 rounded-xs bg-ink-faint/40" style={{ left: at(implied - sigma), width: `${((Math.min(implied + sigma, scale) - Math.max(0, implied - sigma)) / scale) * 100}%` }} />
        <span className="absolute inset-y-0 w-px bg-ink" style={{ left: at(implied) }} />
        <span className="absolute top-1/2 size-2 -translate-x-1/2 -translate-y-1/2 rounded-full" style={{ left: at(w.shares.received), background: color }} />
      </span>
      <span className="font-mono text-xs text-ink-soft">{t("routing.recv", { r: w.shares.received, i: implied.toFixed(1) })}</span>
    </span>
  );
}
