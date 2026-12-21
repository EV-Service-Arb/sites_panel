import { Drawer, DrawerContent, DrawerHeader, DrawerTitle, Popover, PopoverContent, PopoverTrigger, cn } from "@evinvest/uikit";
import { ArrowUpRight } from "lucide-react";
import { useState } from "react";

import { type Calendar, dayTitle, hhmm, wallOf, workerColor } from "@/entities/calendar";
import type { RoutingPicked } from "@/shared/api/schema";
import { useLocale, useT } from "@/shared/i18n";
import { formatCents } from "@/shared/lib/format";
import { hrefOf } from "@/shared/lib/router";
import { DESKTOP_QUERY, useMediaQuery } from "@/shared/lib/use-media-query";

import { type Routed, cents, prob } from "../lib/why";
import { WhyChip, useWhyLabel } from "./why-chip";

export interface RoutingWhyProps extends Routed {
  calendar: Calendar;
  brand: string;
  leadId: string;
  /** The worker the slot is with now. */
  workerId: number;
  startAt: string | null;
  /** With "by the panel · Mon 21:14" after the chip (the appointment's WhyLine, Figma 10:640). */
  byline?: boolean;
}

/** An appointment's routing why: the chip, opening what the panel journaled — a popover on a desktop, a sheet on a phone. */
export function RoutingWhy(props: RoutingWhyProps) {
  const t = useT();
  const locale = useLocale();
  const isDesktop = useMediaQuery(DESKTOP_QUERY);
  const [open, setOpen] = useState(false);
  const { kind, label } = useWhyLabel(props);
  const tz = props.calendar.time_zone;
  const at = (iso: string) => {
    const w = wallOf(iso, tz);
    return `${dayTitle(w.date, locale)} ${hhmm(w.minutes)}`;
  };
  const chip = (
    <button type="button" aria-label={t("routing.why.title")} className="rounded-sm focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none" onClick={isDesktop ? undefined : () => setOpen(true)}>
      <WhyChip kind={kind} label={label} />
    </button>
  );
  const card = <WhyCard {...props} at={at} />;
  return (
    <span className="inline-flex flex-wrap items-center gap-x-2.5 gap-y-1">
      {isDesktop ? (
        <Popover open={open} onOpenChange={setOpen}>
          <PopoverTrigger asChild>{chip}</PopoverTrigger>
          <PopoverContent align="start" className="w-96 p-4">
            {card}
          </PopoverContent>
        </Popover>
      ) : (
        <>
          {chip}
          <Drawer open={open} onOpenChange={setOpen}>
            <DrawerContent tabIndex={-1} className="max-h-[90dvh] pb-[env(safe-area-inset-bottom,0px)] outline-none">
              <DrawerHeader className="sr-only">
                <DrawerTitle>{t("routing.why.title")}</DrawerTitle>
              </DrawerHeader>
              <div className="px-4 pb-4">{card}</div>
            </DrawerContent>
          </Drawer>
        </>
      )}
      {props.byline === true && props.assigned !== null && (
        <span className="text-xs text-ink-soft">
          {props.assigned.by === null ? t("routing.line.byPanel", { at: at(props.assigned.at) }) : t("routing.line.byOperator", { by: props.assigned.by_name ?? t("routing.line.anOperator"), at: at(props.assigned.at) })}
        </span>
      )}
    </span>
  );
}

function WhyCard({ calendar, brand, leadId, workerId, startAt, assigned, pick, at }: RoutingWhyProps & { at: (iso: string) => string }) {
  const t = useT();
  const { kind, label } = useWhyLabel({ assigned, pick });
  const name = nameOf(calendar, workerId);
  const head = (
    <div className="flex items-start justify-between gap-3">
      <span className="text-base font-semibold text-ink">{name}</span>
      <WhyChip kind={kind} label={label} />
    </div>
  );
  if (kind === "operator" || kind === "none") {
    const given = assigned === null ? null : at(assigned.at);
    return (
      <div className="flex flex-col gap-3">
        {head}
        {kind === "none" ? (
          <p className="text-sm text-ink-soft">{t("routing.why.noneBody", { at: given ?? "—" })}</p>
        ) : (
          <>
            <p className="text-sm text-ink-mid">
              {t("routing.why.operatorBody", { name, by: assigned?.by_name ?? t("routing.line.anOperator"), at: given ?? "—" })} {pick !== null && t("routing.why.operatorHad", { name: nameOf(calendar, pick.worker_id) })}
            </p>
            {pick !== null && <PanelPick calendar={calendar} pick={pick} />}
            <p className="text-xs text-ink-faint">{t("routing.why.operatorNote", { name })}</p>
          </>
        )}
      </div>
    );
  }
  if (pick === null) throw new Error(`a ${kind} why without its pick`);
  const slot = startAt === null ? null : at(startAt);
  return (
    <div className="flex flex-col gap-3">
      {head}
      <p className="text-sm text-ink-soft">
        {t("routing.why.picked", { slot: slot ?? "—", area: pick.area ?? t("routing.why.noArea"), at: at(pick.picked_at) })}
        {kind === "explore" && <> {t("routing.why.explored", { name })}</>}
      </p>
      {kind === "only" ? <p className="text-sm text-ink-mid">{t("routing.why.onlyBody")}</p> : <Draw pick={pick} />}
      {kind !== "only" && <Candidates calendar={calendar} pick={pick} />}
      <Excluded calendar={calendar} pick={pick} />
      <div className="flex items-center justify-between text-xs text-ink-faint">
        <span>{t("routing.why.footer", { rev: pick.revision, w: pick.window_days, k: pick.prior_assignments })}</span>
        <a href={hrefOf({ view: "leads", params: { lead: [brand, leadId] } })} className="inline-flex items-center gap-0.5 text-primary-ink hover:underline">
          {t("routing.why.journal")}
          <ArrowUpRight aria-hidden className="size-3" />
        </a>
      </div>
    </div>
  );
}

function nameOf(calendar: Calendar, id: number): string {
  const w = calendar.workers.find((x) => x.worker_id === id);
  if (w === undefined) throw new Error(`worker ${id} picked in calendar ${calendar.id} without being in it`);
  return w.name;
}

/** The draw against ε on 0–10 000: under ε the random share, else the top score. */
function Draw({ pick }: { pick: RoutingPicked }) {
  const t = useT();
  const d = pick.draw % 10_000;
  const n = pick.candidates.length;
  return (
    <div className="flex flex-col gap-2">
      <div className="relative mt-4 h-1.5 rounded-full bg-muted">
        <span className="absolute inset-y-0 left-0 rounded-full bg-chart-6" style={{ width: `${pick.explore_bp / 100}%` }} />
        <span className="absolute -top-1 h-3.5 w-0.5 bg-ink" style={{ left: `${d / 100}%` }} />
        <span className="absolute -top-4 font-mono text-caption text-ink-mid" style={{ left: `${d / 100}%` }}>
          {String(d).padStart(4, "0")}
        </span>
      </div>
      <span className="font-mono text-caption text-chart-6">ε {pick.explore_bp}</span>
      <p className="font-mono text-xs text-ink-mid">
        {pick.mode === "exploit"
          ? t("routing.why.draw.exploit", { draw: String(d).padStart(4, "0"), eps: pick.explore_bp, n })
          : t("routing.why.draw.explore", { draw: String(d).padStart(4, "0"), eps: pick.explore_bp, n, slot: Math.floor(pick.draw / 10_000) % n })}
      </p>
    </div>
  );
}

function Candidates({ calendar, pick }: { calendar: Calendar; pick: RoutingPicked }) {
  const t = useT();
  const locale = useLocale();
  const money = (mc: number) => formatCents(cents(mc), pick.currency, locale);
  return (
    <table className="w-full text-sm">
      <thead>
        <tr className="font-mono text-caption tracking-wide text-ink-faint uppercase">
          <th className="py-1 text-left font-normal">{t("routing.col.candidate")}</th>
          <th className="text-right font-normal">{t("routing.col.n")}</th>
          <th className="text-right font-normal">{t("routing.col.ev")}</th>
          <th className="text-right font-normal">{t("routing.col.prio")}</th>
          <th className="text-right font-normal">{t("routing.col.score")}</th>
          <th className="pr-2 text-right font-normal">{t("routing.col.p")}</th>
        </tr>
      </thead>
      <tbody>
        {pick.candidates.map((c) => (
          <tr key={c.worker_id} className={cn(c.worker_id === pick.worker_id && "bg-active")}>
            <td className="rounded-l-md py-2 pl-2">
              <span className="flex items-center gap-2 text-ink">
                <span aria-hidden className="size-2 flex-none rounded-full" style={{ background: workerColor(calendar.workers, c.worker_id) }} />
                {nameOf(calendar, c.worker_id)}
              </span>
            </td>
            <td className="text-right font-mono text-xs text-ink-soft">{c.assignments}</td>
            <td className="text-right font-mono text-xs text-ink-soft">{money(c.ev_millicents)}</td>
            <td className="text-right font-mono text-xs text-ink-soft">{(c.priority_bp / 10_000).toFixed(2)}</td>
            <td className="text-right font-mono text-xs font-semibold text-ink">{money(c.score_millicents)}</td>
            <td className="rounded-r-md pr-2 text-right font-mono text-xs text-ink-soft">{prob(c.p_ppm)}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

function Excluded({ calendar, pick }: { calendar: Calendar; pick: RoutingPicked }) {
  const t = useT();
  if (pick.excluded.length === 0) return null;
  return (
    <div className="flex flex-col gap-1.5">
      <span className="font-mono text-caption tracking-wide text-ink-faint uppercase">{t("routing.excluded")}</span>
      {pick.excluded.map((o) => (
        <div key={o.worker_id} className="flex justify-between text-sm">
          <span className="text-ink-soft">{nameOf(calendar, o.worker_id)}</span>
          <span className="font-mono text-xs text-ink-faint">{t(`routing.excluded.${o.why}`)}</span>
        </div>
      ))}
    </div>
  );
}

/** What the panel picked before an operator moved it. */
function PanelPick({ calendar, pick }: { calendar: Calendar; pick: RoutingPicked }) {
  const t = useT();
  const { kind, label } = useWhyLabel({ assigned: null, pick });
  return (
    <div className="flex items-center justify-between gap-2 text-sm text-ink-mid">
      {t("routing.why.panelPick")}
      <WhyChip kind={kind} label={`${nameOf(calendar, pick.worker_id)} · ${label}`} />
    </div>
  );
}
