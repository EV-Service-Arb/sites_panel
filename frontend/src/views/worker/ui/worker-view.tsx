import { useResource } from "@evinvest/api/react";
import { Breadcrumb, BreadcrumbItem, BreadcrumbLink, BreadcrumbList, BreadcrumbPage, BreadcrumbSeparator, Button, Settled, Skeleton, cn } from "@evinvest/uikit";
import type { ReactNode } from "react";

import { type Calendar, type CalendarWorker, wallOf, workerColor } from "@/entities/calendar";
import { Signals, cents, pct } from "@/entities/routing";
import { PriorityPopover, useSaveMember } from "@/features/edit-member";
import { api } from "@/shared/api";
import type { RoutingStanding, WorkerPicks, WorkerStanding } from "@/shared/api/schema";
import { useLocale, useT } from "@/shared/i18n";
import { formatCents } from "@/shared/lib/format";
import { gmbParam, useGmbs } from "@/shared/lib/gmbs";
import { hrefOf, useViewParams } from "@/shared/lib/router";
import { DESKTOP_QUERY, useMediaQuery } from "@/shared/lib/use-media-query";
import { useNow } from "@/shared/lib/use-now";
import { EmptyState } from "@/shared/ui/empty-state";
import { ErrorState } from "@/shared/ui/error-state";
import { ScreenFrame } from "@/shared/ui/screen-frame";

import { EvChart } from "./ev-chart";
import { PicksTable } from "./picks-table";
import { ScoreBuilt } from "./score-built";

/** A worker as a calendar's routing sees them (Figma W1): their score built up, their signals, the picks that chose them. */
export function WorkerView() {
  const t = useT();
  const params = useViewParams("worker");
  const calendars = useResource(api(), "/calendars", { params: { query: { gmb: gmbParam(useGmbs()) } } });
  const standing = useResource(api(), "/calendars/{id}/routing", { params: { path: { id: params.calendar } } });
  const picks = useResource(api(), "/calendars/{id}/routing/workers/{worker}", { params: { path: { id: params.calendar, worker: params.worker } } });
  const calendar = calendars.status === "ok" ? calendars.data.calendars.find((c) => c.id === params.calendar) : undefined;
  const member = calendar?.workers.find((w) => w.worker_id === params.worker);
  if (calendars.status === "ok" && member === undefined)
    return (
      <ScreenFrame title={t("routing.title")}>
        <EmptyState title={t("worker.notFound")} description={t("worker.notFound.body")} />
      </ScreenFrame>
    );
  const failed = [calendars, standing, picks].find((r) => r.status === "error");
  if (calendar === undefined || member === undefined || standing.status !== "ok" || picks.status !== "ok")
    return (
      <ScreenFrame title={t("routing.title")}>
        <Settled loading={failed === undefined} skeleton={<Skeleton className="h-96 w-full" />}>
          {failed?.status === "error" && <ErrorState failure={failed.failure} onRetry={failed.reload} />}
        </Settled>
      </ScreenFrame>
    );
  const row = standing.data.workers.find((w) => w.worker_id === member.worker_id);
  if (row === undefined) throw new Error(`worker ${member.worker_id} is a member of calendar ${calendar.id} but stands nowhere in its routing`);
  const reload = () => (calendars.reload(), standing.reload(), picks.reload());
  if (calendars.status !== "ok") throw new Error("a calendar found without its list");
  return <Worker calendar={calendar} calendars={calendars.data.calendars} member={member} standing={standing.data} w={row} picks={picks.data} reload={reload} />;
}

interface Props {
  calendar: Calendar;
  calendars: Calendar[];
  member: CalendarWorker;
  standing: RoutingStanding;
  w: WorkerStanding;
  picks: WorkerPicks;
  reload: () => void;
}

function Worker({ calendar, calendars, member, standing, w, picks, reload }: Props) {
  const t = useT();
  const locale = useLocale();
  const isDesktop = useMediaQuery(DESKTOP_QUERY);
  const people = useResource(api(), "/workers");
  const who = people.status === "ok" ? people.data.workers.find((p) => p.id === w.worker_id) : undefined;
  const today = wallOf(useNow(60_000), calendar.time_zone).date;
  const area = member.coverage === "all" ? null : (member.coverage[0] ?? null); // a request this worker could take: one of their codes
  const slots = useResource(api(), "/calendars/{id}/slots", { params: { path: { id: calendar.id }, query: { from: today, days: 14, ...(area === null ? {} : { postal_code: area }) } } });
  const free = slots.status === "ok" ? slots.data.days.flatMap((d) => d.starts).find((s) => s.worker_ids.includes(w.worker_id)) : undefined;
  const { busy, save } = useSaveMember(calendar, reload);
  const cur = standing.routing.currency;
  const money = (minor: number) => formatCents(Math.round(minor), cur, locale);
  const routed = standing.workers.filter((x) => x.active).length;
  const x = (w.priority_bp / 10_000).toFixed(2);
  const rank = w.active ? t("worker.rankOf", { rank: w.rank, n: routed }) : t("worker.inactive");
  const prio = (
    <PriorityPopover calendar={calendar} member={member} request={free === undefined ? null : { start_at: free.start_at, postal_code: area }} currency={cur} onSaved={reload}>
      <Button variant="outline" size="sm" disabled={!calendar.can_edit} className="border-accent-info-ink font-mono text-accent-info-ink">
        <span className="font-sans text-ink-soft">{t("routing.prio.title")}</span> ×{x}
      </Button>
    </PriorityPopover>
  );
  const metrics: { label: string; value: string; hint: string; warn?: boolean }[] = [
    { label: t("worker.m.score"), value: formatCents(cents(w.score_millicents), cur, locale), hint: t("worker.m.score.hint", { rank: w.rank, n: routed, x }) },
    { label: t("worker.m.ev"), value: formatCents(cents(w.ev_millicents), cur, locale), hint: t("worker.m.ev.hint", { m: w.assignments === 0 ? "—" : money(w.value / w.assignments), n: w.assignments }) },
    { label: t("worker.m.recv"), value: `${w.shares.received} / ${(w.shares.implied_ppm / 1e6).toFixed(1)}`, hint: t("worker.m.recv.hint", { n: w.operator_assigns }) },
    { label: t("worker.m.paid"), value: t("worker.m.paid.of", { paid: w.paid, n: w.assignments }), hint: t("worker.m.paid.hint", { pct: w.assignments === 0 ? "—" : pct((w.paid / w.assignments) * 1e6, locale) }) },
    { label: t("worker.m.noShow"), value: w.assignments === 0 ? "—" : pct((w.no_show / w.assignments) * 1e6, locale), hint: t("worker.m.noShow.hint", { n: w.no_show, of: w.assignments }), warn: w.no_show > 0 },
    { label: t("worker.m.doneUnpaid"), value: String(w.done_unpaid), hint: t("worker.m.doneUnpaid.hint"), warn: w.done_unpaid > 0 },
  ];
  const exploited = w.assignments - w.explored_assignments;
  const read =
    w.explored_assignments > 0 && exploited > 0
      ? t("worker.signals.read", { a: money(w.explored_value / w.explored_assignments), na: w.explored_assignments, b: money((w.value - w.explored_value) / exploited), nb: exploited })
      : null;
  const insight = read !== null && <p className="rounded-md border border-tint-warn-edge bg-tint-warn-fill p-3 text-sm text-accent-warn">{read}</p>;
  const built = <ScoreBuilt standing={standing} w={w} compact={!isDesktop} />;
  const memberships = calendars.filter((c) => c.workers.some((m) => m.worker_id === w.worker_id));

  if (!isDesktop)
    return (
      <ScreenFrame title={w.name} description={t("worker.phone.sub", { cal: calendar.name, rank: w.rank, n: routed })} actions={<div className="flex flex-wrap gap-2">{prio}</div>}>
        <div className="grid grid-cols-2 gap-3">
          {metrics
            .filter((_, i) => i !== 1 && i !== 5)
            .map((m) => (
              <Metric key={m.label} {...m} />
            ))}
        </div>
        {built}
        {insight}
        <PicksTable calendar={calendar} picks={picks} standing={standing} compact />
      </ScreenFrame>
    );

  return (
    <ScreenFrame
      title={w.name}
      {...(who === undefined ? {} : { description: t("worker.contact", { email: who.email, phone: who.phone === null ? "" : ` · ${who.phone}`, signed: t(who.signed_in ? "worker.signedIn" : "worker.invited") }) })}
      actions={
        <div className="flex items-center gap-2">
          {prio}
          {calendar.can_edit && (
            <Button asChild variant="outline" size="sm">
              <a href={hrefOf({ view: "calendar", params: { calendar: calendar.id, settings: true } })}>{t("worker.editArea", { n: w.coverage === "all" ? t("routing.covers.all") : t("routing.covers.codes", { n: w.coverage.length }) })}</a>
            </Button>
          )}
          {calendar.can_edit && (
            <Button variant="outline" size="sm" disabled={busy} onClick={() => void save(member, { active: !member.active })}>
              {t(member.active ? "worker.deactivate" : "worker.activate")}
            </Button>
          )}
        </div>
      }
    >
      <Breadcrumb>
        <BreadcrumbList>
          <BreadcrumbItem>
            <BreadcrumbLink href={hrefOf({ view: "routing", params: { calendar: calendar.id } })}>{t("routing.title")}</BreadcrumbLink>
          </BreadcrumbItem>
          <BreadcrumbSeparator />
          <BreadcrumbItem>
            <BreadcrumbLink href={hrefOf({ view: "routing", params: { calendar: calendar.id } })}>{calendar.name}</BreadcrumbLink>
          </BreadcrumbItem>
          <BreadcrumbSeparator />
          <BreadcrumbItem>
            <BreadcrumbPage>{w.name}</BreadcrumbPage>
          </BreadcrumbItem>
        </BreadcrumbList>
      </Breadcrumb>
      <div className="flex flex-wrap items-center justify-between gap-3">
        <nav className="flex gap-0.5 rounded-md bg-muted p-0.5">
          {memberships.map((c) => (
            <Membership key={c.id} calendar={c} worker={w.worker_id} current={c.id === calendar.id} rank={c.id === calendar.id ? rank : null} />
          ))}
        </nav>
        <span className="font-mono text-xs text-ink-faint">
          {t("worker.window", { w: standing.routing.window_days, m: standing.routing.maturity_days, k: standing.routing.prior_assignments, rev: standing.revision })}
        </span>
      </div>
      <div className="grid gap-3 md:grid-cols-3 xl:grid-cols-6">
        {metrics.map((m) => (
          <Metric key={m.label} {...m} />
        ))}
      </div>
      <div className="flex flex-col gap-4 xl:flex-row xl:items-start">
        <div className="flex min-w-0 flex-1 flex-col gap-4">
          {built}
          <EvChart calendar={calendar} standing={standing} w={w} picks={picks} />
        </div>
        <section className="flex flex-col gap-2 rounded-lg border border-border bg-card p-4 xl:w-96 xl:flex-none">
          <h2 className="flex items-baseline gap-2 font-mono text-xs">
            <span className="font-medium tracking-wide text-ink-soft uppercase">{t("worker.signals")}</span>
            <span className="text-ink-faint">{t("worker.signals.note")}</span>
          </h2>
          <Signals w={w} currency={cur} layout="rows" />
          {insight}
        </section>
      </div>
      <PicksTable calendar={calendar} picks={picks} standing={standing} compact={false} />
    </ScreenFrame>
  );
}

/** A calendar the worker is a member of, with their rank in it. */
function Membership({ calendar, worker, current, rank }: { calendar: Calendar; worker: number; current: boolean; rank: string | null }) {
  return (
    <a href={hrefOf({ view: "worker", params: { calendar: calendar.id, worker } })} aria-current={current ? "page" : undefined} className={cn("flex items-center gap-2 rounded-sm px-3 py-1 text-sm", current ? "bg-primary text-on-primary" : "text-ink-mid hover:bg-hover")}>
      <span aria-hidden className="size-2 rounded-full" style={{ background: workerColor(calendar.workers, worker) }} />
      {calendar.name}
      {rank !== null && <span className="font-mono text-xs">{rank}</span>}
    </a>
  );
}

function Metric({ label, value, hint, warn }: { label: string; value: ReactNode; hint: string; warn?: boolean }) {
  return (
    <div className="flex flex-col gap-1 rounded-lg border border-border bg-card p-4">
      <span className="text-sm text-ink-soft">{label}</span>
      <span className={cn("font-mono text-figure-m", warn ? "text-accent-warn" : "text-ink")}>{value}</span>
      <span className="text-xs text-ink-faint">{hint}</span>
    </div>
  );
}
