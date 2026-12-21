import { useResource } from "@evinvest/api/react";
import { Button, Count } from "@evinvest/uikit";
import { CalendarPlus } from "lucide-react";

import { type Calendar, dayTitle } from "@/entities/calendar";
import { type Lead, contactOf } from "@/entities/lead";
import { api } from "@/shared/api";
import { useLocale, useT } from "@/shared/i18n";
import { formatWait } from "@/shared/lib/format";
import { gmbParam, useGmbs } from "@/shared/lib/gmbs";
import { useNow } from "@/shared/lib/use-now";
import { useRereadOn } from "@/shared/lib/use-reread-on";
import { ErrorState } from "@/shared/ui/error-state";

/** The calendar's leads that asked for a slot and have none yet, the oldest wait first; the read itself for its loading and failure. */
export function useWaiting(calendar: Calendar, version: number) {
  const read = useResource(api(), "/leads", { params: { query: { booking: "requested", brand: calendar.brand, gmb: gmbParam(useGmbs()), limit: 200 } } });
  useRereadOn(version, read.reload);
  const waiting: Lead[] =
    read.status === "ok" ? read.data.leads.filter((l) => l.location !== null && calendar.places.includes(l.location)).sort((a, b) => (a.created_at ?? "").localeCompare(b.created_at ?? "")) : [];
  return { read, waiting };
}

/** "Unbooked leads waiting": who asked for a day, and a Book beside each. */
export function WaitingLeads({ calendar, version, mayBook, onBook }: { calendar: Calendar; version: number; mayBook: boolean; onBook: (lead: Lead) => void }) {
  const t = useT();
  const locale = useLocale();
  const now = useNow();
  const { read, waiting } = useWaiting(calendar, version);
  return (
    <section className="flex flex-col gap-3 rounded-lg border border-border p-4 xl:w-80 xl:flex-none">
      <h2 className="flex items-center justify-between font-mono text-xs uppercase tracking-wide text-ink-soft">
        {t("cal.waiting")}
        <Count count={waiting.length} />
      </h2>
      {read.status === "error" && <ErrorState failure={read.failure} onRetry={read.reload} />}
      {read.status === "ok" && waiting.length === 0 && <p className="text-sm text-ink-soft">{t("cal.waiting.none")}</p>}
      <ul className="flex flex-col gap-3">
        {waiting.map((l) => {
          const c = contactOf(l.pii);
          const b = l.booking;
          const wish = [b.preferred_date && dayTitle(b.preferred_date, locale), b.preferred_part && t(`booking.part.${b.preferred_part}`)].filter(Boolean).join(" · ");
          const since = l.created_at === null ? null : formatWait((now - Date.parse(l.created_at)) / 1000, t);
          return (
            <li key={`${l.brand}/${l.lead_id}`} className="flex items-start justify-between gap-2">
              <div className="flex min-w-0 flex-col text-sm">
                <span className="text-ink">
                  {c.name ?? c.phone ?? l.lead_id} {wish && <span className="text-accent-warn">{t("cal.waiting.wants", { wish })}</span>}
                </span>
                <span className="truncate text-xs text-ink-soft">{[c.need, l.location, since].filter(Boolean).join(" · ")}</span>
              </div>
              {mayBook && (
                <Button variant="outline" size="sm" onClick={() => onBook(l)}>
                  <CalendarPlus aria-hidden />
                  {t("cal.book")}
                </Button>
              )}
            </li>
          );
        })}
      </ul>
    </section>
  );
}
