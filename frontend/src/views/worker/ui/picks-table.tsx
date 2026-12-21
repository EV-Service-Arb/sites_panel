import { type Calendar, dayTitle, hhmm, wallOf } from "@/entities/calendar";
import { WhyChip, pct, prob } from "@/entities/routing";
import type { RoutingStanding, WorkerPicks } from "@/shared/api/schema";
import { useLocale, useT } from "@/shared/i18n";
import { formatCents } from "@/shared/lib/format";
import { hrefOf } from "@/shared/lib/router";
import { useNow } from "@/shared/lib/use-now";
import { cn } from "@evinvest/uikit";

type Pick = WorkerPicks["picks"][number];

const OUTCOME_TONE: Record<string, string> = { no_show: "text-accent-warn", canceled: "text-ink-faint" };

/** The window's picks that chose them, newest first: why, what became of the lead, when it counts. */
export function PicksTable({ calendar, picks, standing, compact }: { calendar: Calendar; picks: WorkerPicks; standing: RoutingStanding; compact: boolean }) {
  const t = useT();
  const locale = useLocale();
  const now = useNow(60_000);
  const tz = calendar.time_zone;
  const at = (iso: string) => {
    const w = wallOf(iso, tz);
    return `${dayTitle(w.date, locale)} ${hhmm(w.minutes)}`;
  };
  const chip = ({ given: g }: Pick) => {
    switch (g.kind) {
      case "operator":
        return <WhyChip kind="operator" label={t("routing.why.movedBy", { by: g.by_name ?? t("routing.line.anOperator") })} />;
      case "none":
        return <WhyChip kind="none" label={t("routing.why.none")} />;
      case "pick":
        return g.candidates === 1 ? <WhyChip kind="only" label={t("routing.why.only")} /> : g.mode === "exploit" ? <WhyChip kind="exploit" label={t("routing.why.exploit", { p: pct(g.p_ppm, locale) })} /> : <WhyChip kind="explore" label={t("routing.why.explore", { n: g.candidates })} />;
    }
  };
  const outcome = (p: Pick) => (!p.still_theirs ? t("worker.movedAway") : p.paid ? t("worker.paid") : p.status === "done" ? t("worker.doneUnpaid") : t(`booking.status.${p.status}`));
  const tone = (p: Pick) => (p.still_theirs && p.status === "done" && !p.paid ? "text-accent-warn" : (OUTCOME_TONE[p.status] ?? "text-ink-mid"));
  const request = (p: Pick) => [p.postal_code ?? t("routing.why.noArea"), p.start_at === null ? null : at(p.start_at)].filter((x) => x !== null).join(" · ");
  const counts = (p: Pick) => (p.matures_at === null ? "—" : Date.parse(p.matures_at) <= now ? t("worker.counts") : t("worker.matures", { at: dayTitle(wallOf(p.matures_at, tz).date, locale) }));
  const matured = picks.picks.filter((p) => p.matures_at !== null && Date.parse(p.matures_at) <= now).length;
  const moved = picks.picks.filter((p) => !p.still_theirs).length;
  const panelPicks = picks.picks.filter((p) => p.given.kind === "pick").length;
  const key = (p: Pick) => `${p.brand_id}/${p.lead_id}/${p.given_at}`;
  const lead = (p: Pick) => hrefOf({ view: "leads", params: { lead: [p.brand_id, p.lead_id] } });

  if (compact)
    return (
      <section className="flex flex-col">
        <h2 className="pb-2 font-mono text-xs font-medium tracking-wide text-ink-soft uppercase">{t("worker.recent")}</h2>
        {picks.picks.length === 0 && <p className="text-sm text-ink-soft">{t("worker.picks.none")}</p>}
        {picks.picks.slice(0, 10).map((p) => (
          <a key={key(p)} href={lead(p)} className="flex items-center justify-between gap-2 border-b border-border-subtle py-3">
            <span className="flex flex-col items-start gap-1.5">
              <span className="text-sm text-ink">
                {at(p.given_at)} · {request(p)}
              </span>
              {chip(p)}
            </span>
            <span className={cn("text-sm", tone(p))}>{outcome(p)}</span>
          </a>
        ))}
      </section>
    );

  return (
    <section className="flex flex-col rounded-lg border border-border bg-card">
      <header className="flex items-center justify-between gap-3 px-4 py-3 font-mono text-xs">
        <span className="flex items-baseline gap-2">
          <span className="font-medium tracking-wide text-ink-soft uppercase">{t("worker.picks")}</span>
          <span className="text-ink-faint">{t("worker.picks.note", { cal: calendar.name })}</span>
        </span>
        <span className="text-ink-faint">{t("worker.picks.matureNote", { n: standing.routing.maturity_days })}</span>
      </header>
      {picks.picks.length === 0 ? (
        <p className="px-4 pb-4 text-sm text-ink-soft">{t("worker.picks.none")}</p>
      ) : (
        <table className="w-full text-sm">
          <thead>
            <tr className="border-y border-border-subtle font-mono text-caption tracking-wide text-ink-faint uppercase">
              <th className="px-4 py-2 text-left font-normal">{t("worker.col.picked")}</th>
              <th className="text-left font-normal">{t("worker.col.request")}</th>
              <th className="text-left font-normal">{t("worker.col.why")}</th>
              <th className="text-right font-normal">{t("worker.col.p")}</th>
              <th className="pl-6 text-left font-normal">{t("worker.col.outcome")}</th>
              <th className="text-right font-normal">{t("worker.col.billed")}</th>
              <th className="text-right font-normal">{t("worker.col.commission")}</th>
              <th className="px-4 text-left font-normal">{t("worker.col.counts")}</th>
            </tr>
          </thead>
          <tbody>
            {picks.picks.map((p) => (
              <tr key={key(p)} className="border-b border-border-subtle last:border-b-0 hover:bg-hover">
                <td className="px-4 py-2.5 text-ink">{at(p.given_at)}</td>
                <td>
                  <a href={lead(p)} className="text-ink-mid hover:underline">
                    {request(p)}
                  </a>
                </td>
                <td>{chip(p)}</td>
                <td className="text-right font-mono text-xs text-ink-soft">{p.given.kind === "pick" ? prob(p.given.p_ppm) : "—"}</td>
                <td className={cn("pl-6", tone(p))}>{outcome(p)}</td>
                <td className="text-right font-mono text-ink-soft">{p.paid ? formatCents(p.billed, standing.routing.currency, locale) : "—"}</td>
                <td className="text-right font-mono text-ink">{p.paid ? formatCents(p.commission, standing.routing.currency, locale) : "—"}</td>
                <td className="px-4 text-xs text-ink-soft">{counts(p)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      <footer className="px-4 py-3 text-xs text-ink-faint">{t("worker.picks.foot", { matured, n: panelPicks, moved })}</footer>
    </section>
  );
}