import { useResource } from "@evinvest/api/react";
import { Input, Select, SelectContent, SelectItem, SelectTrigger, SelectValue, cn } from "@evinvest/uikit";
import { useEffect, useId, useState } from "react";

import { type Calendar, dayTitle, hhmm, wallOf, workerColor } from "@/entities/calendar";
import { WhyChip, cents, pct } from "@/entities/routing";
import { api } from "@/shared/api";
import type { RoutingPreview, RoutingStanding } from "@/shared/api/schema";
import { useLocale, useT } from "@/shared/i18n";
import { formatCents } from "@/shared/lib/format";
import { useNow } from "@/shared/lib/use-now";

export interface Request {
  start_at: string;
  postal_code: string | null;
}

const POSTAL = /^[0-9]{5}$/;

/** Who a request from a postal code at a start would go to now, and each one's chance (Figma R1, right). */
export function NextRequest({ calendar, standing, onRequest, compact }: { calendar: Calendar; standing: RoutingStanding; onRequest: (r: Request | null) => void; compact: boolean }) {
  const t = useT();
  const locale = useLocale();
  const id = useId();
  const tz = calendar.time_zone;
  const today = wallOf(useNow(60_000), tz).date;
  const [code, setCode] = useState("");
  const postal = POSTAL.test(code) ? code : null;
  const slots = useResource(api(), "/calendars/{id}/slots", { params: { path: { id: calendar.id }, query: { from: today, days: 14, ...(postal === null ? {} : { postal_code: postal }) } } });
  const starts = slots.status === "ok" ? slots.data.days.flatMap((d) => d.starts.map((s) => s.start_at)) : [];
  const [picked, setPicked] = useState<string | null>(null);
  const start = (picked !== null && starts.includes(picked) ? picked : null) ?? starts[0] ?? null;
  useEffect(() => onRequest(start === null ? null : { start_at: start, postal_code: postal }), [start, postal, onRequest]);
  const at = (iso: string) => {
    const w = wallOf(iso, tz);
    return `${dayTitle(w.date, locale)} · ${hhmm(w.minutes)}`;
  };

  const inputs = (
    <div className={cn("grid gap-3", compact ? "grid-cols-2" : "grid-cols-(--grid-routing-request)")}>
      <label className="flex flex-col gap-1 text-xs text-ink-soft" htmlFor={`${id}-code`}>
        {t("routing.next.postal")}
        <Input id={`${id}-code`} inputMode="numeric" maxLength={5} placeholder={t("routing.next.postal.none")} value={code} onChange={(e) => setCode(e.target.value.replace(/[^0-9]/g, ""))} className="font-mono" />
      </label>
      <label className="flex flex-col gap-1 text-xs text-ink-soft" htmlFor={`${id}-start`}>
        {t("routing.next.start")}
        <Select value={start ?? ""} onValueChange={setPicked}>
          <SelectTrigger id={`${id}-start`} className="w-full font-mono" disabled={starts.length === 0}>
            <SelectValue placeholder="—" />
          </SelectTrigger>
          <SelectContent>
            {starts.slice(0, 60).map((s) => (
              <SelectItem key={s} value={s}>
                {at(s)}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      </label>
    </div>
  );

  return (
    <section className="flex flex-col gap-3 rounded-lg border border-border bg-card p-4">
      <h2 className="flex items-baseline gap-2 font-mono text-xs">
        <span className="font-medium tracking-wide text-ink-soft uppercase">{t("routing.next")}</span>
        <span className="text-ink-faint">{t("routing.next.note")}</span>
      </h2>
      {inputs}
      {slots.status === "ok" && start === null && <p className="text-sm text-ink-soft">{t("routing.next.noStart")}</p>}
      {start !== null && <Preview calendar={calendar} standing={standing} start={start} postal={postal} compact={compact} />}
    </section>
  );
}

function Preview({ calendar, standing, start, postal, compact }: { calendar: Calendar; standing: RoutingStanding; start: string; postal: string | null; compact: boolean }) {
  const preview = useResource(api(), "/calendars/{id}/routing/preview", { params: { path: { id: calendar.id }, query: { start_at: start, ...(postal === null ? {} : { postal_code: postal }) } } });
  if (preview.status !== "ok") return <div className="h-40" />;
  return <Ranked calendar={calendar} p={preview.data} currency={standing.routing.currency} compact={compact} />;
}

function Ranked({ calendar, p, currency, compact }: { calendar: Calendar; p: RoutingPreview; currency: string; compact: boolean }) {
  const t = useT();
  const locale = useLocale();
  const name = (id: number) => {
    const w = calendar.workers.find((x) => x.worker_id === id);
    if (w === undefined) throw new Error(`worker ${id} previewed in calendar ${calendar.id} without being in it`);
    return w.name;
  };
  const out = (why: string) => p.excluded.filter((o) => o.why === why).length;
  const members = p.candidates.length + p.excluded.length;
  const active = members - out("inactive");
  const cover = active - out("not_covering");
  const free = p.candidates.length;
  const time = hhmm(wallOf(p.start_at, calendar.time_zone).minutes);
  const steps = [
    { n: members, label: t("routing.next.members", { n: members }), why: null },
    { n: active, label: t("routing.next.active", { n: active }), why: "inactive" },
    { n: cover, label: p.postal_code === null ? t("routing.next.coverAny", { n: cover }) : t("routing.next.cover", { n: cover, code: p.postal_code }), why: "not_covering" },
    { n: free, label: t("routing.next.free", { n: free, time }), why: "not_free" },
  ] as const;
  const eps = pct(p.explore_bp * 100, locale);
  const exploit = pct((10_000 - p.explore_bp) * 100, locale);
  const first = p.candidates[0];
  const outNames = p.excluded.map((o) => `${name(o.worker_id)} ${t(`routing.excluded.${o.why}`)}`).join(", ");

  const shareBar = (
    <div className="flex h-6 overflow-hidden rounded-sm">
      {p.candidates.map((c, i) => (
        <span key={c.worker_id} className="flex items-center truncate px-1.5 font-mono text-xs text-background" style={{ width: `${c.p_ppm / 10_000}%`, background: workerColor(calendar.workers, c.worker_id) }}>
          {i === 0 && `${name(c.worker_id)} ${pct(c.p_ppm, locale)}`}
        </span>
      ))}
    </div>
  );
  if (p.refused !== null) return <p className="text-sm text-accent-warn">{t("routing.next.refused", { why: p.refused })}</p>;
  if (compact)
    return (
      <div className="flex flex-col gap-2">
        {shareBar}
        <p className="text-xs text-ink-soft">{t("routing.next.short", { rest: p.candidates.slice(1).map((c) => `${name(c.worker_id)} ${pct(c.p_ppm, locale)}`).join(", ") || "—", out: outNames || "—" })}</p>
      </div>
    );
  return (
    <div className="flex flex-col gap-3">
      <ul className="flex flex-col gap-1.5">
        {steps.map((s) => (
          <li key={s.label} className="grid grid-cols-(--grid-routing-funnel) items-center gap-3 text-sm">
            <span className="h-2.5 rounded-xs bg-ink-faint" style={{ width: `${members === 0 ? 0 : (s.n / members) * 100}%` }} />
            <span className="text-ink-mid">{s.label}</span>
            <span className="truncate text-right text-xs text-ink-faint">
              {s.why !== null &&
                p.excluded
                  .filter((o) => o.why === s.why)
                  .map((o) => name(o.worker_id))
                  .join(", ")}
            </span>
          </li>
        ))}
      </ul>
      {shareBar}
      <ul className="flex flex-col gap-2">
        {p.candidates.map((c, i) => (
          <li key={c.worker_id} className="flex items-center gap-2 text-sm">
            <span aria-hidden className="size-2 flex-none rounded-full" style={{ background: workerColor(calendar.workers, c.worker_id) }} />
            <span className="min-w-0 truncate text-ink">{name(c.worker_id)}</span>
            {p.candidates.length === 1 ? <WhyChip kind="only" label={t("routing.why.only")} /> : i === 0 ? <WhyChip kind="exploit" label={t("routing.next.top")} /> : <WhyChip kind="explore" label={t("routing.next.randomOnly")} />}
            <span className="ml-auto flex-none font-mono text-xs text-ink-soft">{formatCents(cents(c.ev_millicents), currency, locale)}</span>
            <span className="w-12 flex-none text-right font-mono font-semibold text-ink">{pct(c.p_ppm, locale)}</span>
          </li>
        ))}
      </ul>
      {first !== undefined && p.candidates.length > 1 && <p className="text-xs text-ink-faint">{t("routing.next.foot", { eps, exploit, n: p.candidates.length })}</p>}
    </div>
  );
}
