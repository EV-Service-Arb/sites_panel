import { Card, CardContent, CardHeader, CardTitle, cn } from "@evinvest/uikit";
import type { ReactNode } from "react";

import type { Closer } from "@/shared/api/schema";
import { type T, useT } from "@/shared/i18n";
import { formatShare } from "@/shared/lib/share";

/** Seconds as a closer reads them: "38 s", "1 min 05 s", "4 min", "2 h 10 min". */
function formatSeconds(s: number, t: T): string {
  if (s < 60) return t("closers.s", { n: s });
  const mins = Math.floor(s / 60);
  if (mins >= 60) return t("closers.hMin", { h: Math.floor(mins / 60), m: mins % 60 });
  const rest = s % 60;
  return rest === 0 ? t("closers.min", { n: mins }) : t("closers.minS", { m: mins, s: String(rest).padStart(2, "0") });
}

/** Past a minute the median is late: the speed-to-lead target is a call within it. */
const LATE_S = 60;

/**
 * Per person who contacted leads first: how fast (median, p90, share under a minute) and how far
 * those leads went. A table from sm on; below, each person's metrics two by two.
 */
export function ClosersBlock({ closers }: { closers: Closer[] }) {
  const t = useT();
  return (
    <Card className="gap-3 py-4">
      <CardHeader className="px-4">
        <CardTitle className="flex flex-wrap items-baseline gap-x-2 text-xs font-medium text-ink-soft">
          <span className="uppercase tracking-wide">{t("closers.title")}</span>
          <span className="font-normal">{t("closers.subtitle")}</span>
        </CardTitle>
      </CardHeader>
      <CardContent className="flex flex-col gap-2 px-4">
        {closers.length === 0 ? (
          <p className="py-2 text-sm text-ink-soft">{t("closers.empty")}</p>
        ) : (
          <>
            <div aria-hidden className="hidden grid-cols-(--grid-closer-row) gap-x-3 pb-1 text-xs text-ink-soft sm:grid">
              <span>{t("closers.person")}</span>
              <span className="text-right">{t("closers.leads")}</span>
              <span className="text-right">{t("closers.firstContact")}</span>
              <span className="text-right">{t("closers.under60")}</span>
              <span className="text-right">{t("closers.quoted")}</span>
              <span className="text-right">{t("closers.won")}</span>
            </div>
            <ul className="flex flex-col divide-y divide-border border-t border-border">
              {closers.map((c) => (
                <li key={c.user} className="grid grid-cols-2 gap-x-3 gap-y-2 py-2.5 text-sm sm:grid-cols-(--grid-closer-row) sm:items-center">
                  <span className="min-w-0 truncate font-medium text-ink">{c.name ?? t("closers.unseen")}</span>
                  <span className="text-right tabular-nums text-ink-soft sm:text-ink">
                    <span className="sm:hidden">{t("closers.leadsN", { n: c.leads })}</span>
                    <span className="hidden sm:inline">{c.leads}</span>
                  </span>
                  <Metric label={t("closers.firstContact")}>
                    <span className={cn(c.first_contact.median_s > LATE_S ? "text-accent-warn" : "text-ink")}>{formatSeconds(c.first_contact.median_s, t)}</span>
                    <span className="block text-xs text-ink-soft">{t("closers.p90", { wait: formatSeconds(c.first_contact.p90_s, t) })}</span>
                  </Metric>
                  <Metric label={t("closers.under60")}>{formatShare(c.under_60s, t)}</Metric>
                  <Metric label={t("closers.quoted")}>{formatShare(c.quoted, t)}</Metric>
                  <Metric label={t("closers.won")}>{formatShare(c.won, t)}</Metric>
                </li>
              ))}
            </ul>
            <p className="text-xs text-ink-soft">{t("closers.note")}</p>
          </>
        )}
      </CardContent>
    </Card>
  );
}

function Metric({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex flex-col tabular-nums sm:text-right">
      <span className="text-xs text-ink-soft sm:sr-only">{label}</span>
      <span className="text-ink">{children}</span>
    </div>
  );
}
