import { Badge, Button, cn } from "@evinvest/uikit";
import { ChevronLeft, ChevronRight, Euro, Hourglass, MapPin, Navigation, Phone } from "lucide-react";
import type { ReactNode } from "react";

import { BookingBadge, dialable } from "@/entities/lead";
import { api } from "@/shared/api";
import { useLocale, useT } from "@/shared/i18n";
import { formatCents } from "@/shared/lib/format";
import { notifyFailure } from "@/shared/ui/notify";

import { type Money, STEPS, type Slotted, type Stage, clock, collectOf, customerOf, depositOf, isClosed, mapsUrl, paidOf, stageOf, textOf } from "../model/job";

export function useMoney() {
  const locale = useLocale();
  return (m: Money) => formatCents(m.cents, m.currency, locale);
}

/** The `tel:` link; the tap is journaled (`booking.called`) beside it, never in its way. */
export function CallLink({ job, children, size = "touch" }: { job: Slotted; children: ReactNode; size?: "touch" | "sm" }) {
  const t = useT();
  const tel = dialable(customerOf(job).phone);
  if (tel === null) return null;
  const called = () => {
    if (job.booking.status !== "booked") return;
    void api()
      .POST("/jobs/{brand}/{lead}/called", { params: { path: { brand: job.brand, lead: job.lead_id } } })
      .then(({ error }) => error && notifyFailure(error, t));
  };
  return (
    <Button asChild variant="outline" size={size}>
      <a href={`tel:${tel}`} onClick={called}>
        <Phone aria-hidden />
        {children}
      </a>
    </Button>
  );
}

export function NavigateLink({ job, children, size = "touch" }: { job: Slotted; children: ReactNode; size?: "touch" | "sm" }) {
  const address = textOf(job, "address") ?? textOf(job, "locality");
  if (address === null) return null;
  return (
    <Button asChild variant="outline" size={size}>
      <a href={mapsUrl(address)} target="_blank" rel="noreferrer">
        <Navigation aria-hidden />
        {children}
      </a>
    </Button>
  );
}

/** "€30 deposit paid · collect ~€110". */
export function MoneyLine({ job }: { job: Slotted }) {
  const t = useT();
  const money = useMoney();
  const deposit = depositOf(job);
  const collect = collectOf(job);
  const parts = [deposit && t("jobs.money.deposit", { amount: money(deposit) }), collect && collect.cents > 0 && t("jobs.money.collect", { amount: money(collect) })].filter(Boolean);
  if (parts.length === 0) return null;
  return <Line icon={<Euro aria-hidden />}>{parts.join(" · ")}</Line>;
}

export function Line({ icon, children, end, className }: { icon: ReactNode; children: ReactNode; end?: ReactNode; className?: string }) {
  return (
    <div className={cn("flex items-center gap-3 text-sm text-ink [&>svg]:size-4 [&>svg]:shrink-0 [&>svg]:text-ink-soft", className)}>
      {icon}
      <span className="min-w-0 flex-1">{children}</span>
      {end}
    </div>
  );
}

/** Where, how to reach them, and what is left to take. */
export function InfoCard({ job, children }: { job: Slotted; children?: ReactNode }) {
  const t = useT();
  const c = customerOf(job);
  const address = textOf(job, "address") ?? textOf(job, "locality");
  return (
    <section className="flex flex-col gap-3 rounded-xl border border-border p-4">
      {children}
      {address && (
        <Line icon={<MapPin aria-hidden />} end={<NavigateLink job={job} size="sm">{t("jobs.go")}</NavigateLink>}>
          {address}
        </Line>
      )}
      {c.phone && (
        <Line icon={<Phone aria-hidden />} end={<CallLink job={job} size="sm">{t("call.call")}</CallLink>}>
          {[c.name && firstOf(c.name), c.phone].filter(Boolean).join(" · ")}
        </Line>
      )}
      <MoneyLine job={job} />
    </section>
  );
}

const firstOf = (name: string) => name.trim().split(/\s+/)[0];

export function Stepper({ at }: { at: number }) {
  const t = useT();
  return (
    <ol className="grid grid-cols-4 text-center text-xs">
      {STEPS.map((s, i) => (
        <li key={s} aria-current={i === at ? "step" : undefined} className={cn("flex flex-col items-center gap-1", i < at ? "text-ink-soft" : i === at ? "font-semibold text-ink" : "text-ink-faint")}>
          <span className={cn("size-3 rounded-full border-2", i < at ? "border-primary bg-primary" : i === at ? "border-primary" : "border-ink-faint")} />
          {t(`jobs.step.${s}`)}
        </li>
      ))}
    </ol>
  );
}

export function StageBadge({ job, stage, now }: { job: Slotted; stage: Stage; now: number }) {
  const t = useT();
  const money = useMoney();
  const progress = job.booking.progress;
  switch (stage) {
    case "on_the_way":
      return <Badge tone="info">{t("jobs.step.on_the_way")}</Badge>;
    case "on_site":
      if (progress === null) throw new Error(`${job.lead_id}: on site without progress`);
      return <Badge tone="positive">{t("jobs.badge.onSite", { min: Math.max(0, Math.floor((now - Date.parse(progress.at)) / 60_000)) })}</Badge>;
    case "paid": {
      const paid = paidOf(job);
      return <Badge tone="positive">{paid ? t("jobs.badge.paid", { amount: money(paid) }) : t("jobs.step.paid")}</Badge>;
    }
    case "done": {
      const collect = collectOf(job);
      return <Badge tone="warn">{collect && collect.cents > 0 ? t("jobs.badge.collect", { amount: money(collect) }) : t("jobs.step.done")}</Badge>;
    }
    case "held":
      if (job.booking.hold_until === null) throw new Error(`${job.lead_id}: held without hold_until`);
      return (
        <Badge tone="info" title={t("booking.status.held")}>
          <Hourglass aria-hidden />
          {clock(job, job.booking.hold_until)}
        </Badge>
      );
    default:
      return <BookingBadge booking={job.booking} />;
  }
}

export function JobRow({ job, now, onOpen }: { job: Slotted; now: number; onOpen: () => void }) {
  const c = customerOf(job);
  const stage = stageOf(job);
  const closed = isClosed(stage);
  return (
    <li>
      <button type="button" className={cn("flex w-full items-start gap-3 rounded-lg border border-border p-3 text-left", stage === "held" && "border-dashed")} onClick={onOpen}>
        <span className={cn("font-mono text-sm font-semibold", closed ? "text-ink-soft" : "text-ink")}>{clock(job, job.start)}</span>
        <span className="flex min-w-0 flex-1 flex-col text-sm">
          <span className={cn("truncate", closed ? "text-ink-soft" : "font-semibold text-ink")}>{c.name ?? c.phone ?? job.lead_id}</span>
          <span className="truncate text-ink-soft">{[c.need, textOf(job, "locality")].filter(Boolean).join(" · ")}</span>
        </span>
        <StageBadge job={job} stage={stage} now={now} />
        <ChevronRight aria-hidden className="size-4 self-center text-ink-soft" />
      </button>
    </li>
  );
}

export function BackRow({ label, onBack }: { label: string; onBack: () => void }) {
  return (
    <Button variant="ghost" size="sm" className="self-start text-primary-ink" onClick={onBack}>
      <ChevronLeft aria-hidden />
      {label}
    </Button>
  );
}

export function SectionTitle({ children, end }: { children: ReactNode; end?: ReactNode }) {
  return (
    <h3 className="flex items-baseline justify-between font-mono text-xs uppercase tracking-wide text-ink-soft">
      {children}
      {end && <span className="normal-case tracking-normal">{end}</span>}
    </h3>
  );
}
