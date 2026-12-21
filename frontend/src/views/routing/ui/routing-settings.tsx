import { Button } from "@evinvest/uikit";

import type { Calendar } from "@/entities/calendar";
import { cents, pct } from "@/entities/routing";
import type { RoutingStanding } from "@/shared/api/schema";
import { useLocale, useT } from "@/shared/i18n";
import { formatCents } from "@/shared/lib/format";
import { hrefOf } from "@/shared/lib/router";

/** The calendar's routing settings as saved, and what the random share cost in the last month of the window. */
export function RoutingSettings({ calendar, standing }: { calendar: Calendar; standing: RoutingStanding }) {
  const t = useT();
  const locale = useLocale();
  const r = standing.routing;
  const month = standing.exploration.at(-1);
  const explored = month === undefined ? 0 : month.explored.reduce((s, e) => s + e.n, 0);
  const rows = [
    { label: t("routing.settings.window"), hint: t("routing.settings.window.hint"), value: t("routing.settings.days", { n: r.window_days }) },
    { label: t("routing.settings.maturity"), hint: t("routing.settings.maturity.hint", { n: r.maturity_days }), value: t("routing.settings.days", { n: r.maturity_days }) },
    { label: t("routing.settings.prior"), hint: t("routing.settings.prior.hint"), value: String(r.prior_assignments) },
    { label: t("routing.settings.currency"), hint: t("routing.settings.currency.hint"), value: r.currency },
  ];
  return (
    <section className="flex flex-col gap-3 rounded-lg border border-border bg-card p-4">
      <header className="flex items-center justify-between gap-2">
        <h2 className="flex items-baseline gap-2 font-mono text-xs">
          <span className="font-medium tracking-wide text-ink-soft uppercase">{t("routing.settings")}</span>
          <span className="text-ink-faint">{t("routing.settings.note", { n: standing.revision })}</span>
        </h2>
        {calendar.can_edit && (
          <Button asChild variant="outline" size="sm">
            <a href={hrefOf({ view: "calendar", params: { calendar: calendar.id, settings: true } })}>{t("routing.settings.edit")}</a>
          </Button>
        )}
      </header>
      <div className="flex flex-col gap-2">
        <div className="flex items-baseline justify-between">
          <span className="text-sm text-ink">{t("routing.settings.explore")}</span>
          <span className="font-mono text-lg text-chart-6">{pct(r.explore_bp * 100, locale)}</span>
        </div>
        <div className="relative h-1.5 rounded-full bg-muted">
          <span className="absolute inset-y-0 left-0 rounded-full bg-chart-6" style={{ width: `${r.explore_bp / 100}%` }} />
        </div>
        <p className="text-xs text-ink-faint">
          {month === undefined || month.picks === 0
            ? t("routing.settings.explore.none")
            : t("routing.settings.explore.hint", {
                month: new Date(`${month.month}T00:00:00Z`).toLocaleDateString(locale, { month: "long", timeZone: "UTC" }),
                n: explored,
                picks: month.picks,
                money: formatCents(cents(month.given_up_per_pick_millicents), r.currency, locale),
              })}
        </p>
      </div>
      <dl className="flex flex-col">
        {rows.map((row) => (
          <div key={row.label} className="flex items-start justify-between gap-3 border-t border-border-subtle py-2.5">
            <span className="flex flex-col">
              <dt className="text-sm text-ink">{row.label}</dt>
              <span className="text-xs text-ink-faint">{row.hint}</span>
            </span>
            <dd className="font-mono text-sm whitespace-nowrap text-ink">{row.value}</dd>
          </div>
        ))}
      </dl>
    </section>
  );
}
