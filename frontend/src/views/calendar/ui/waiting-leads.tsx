import { useResource } from "@evinvest/api/react";
import { Button } from "@evinvest/uikit";
import { CalendarPlus } from "lucide-react";

import { type Calendar, dayTitle } from "@/entities/calendar";
import { type Lead, contactOf } from "@/entities/lead";
import { api } from "@/shared/api";
import { useLocale, useT } from "@/shared/i18n";
import { formatWait } from "@/shared/lib/format";
import { gmbParam, useGmbs } from "@/shared/lib/gmbs";
import { useNow } from "@/shared/lib/use-now";
import { useRereadOn } from "@/shared/lib/use-reread-on";

/** The calendar's leads that asked for a slot and have none yet, the oldest wait first. */
export function useWaiting(calendar: Calendar, version: number): Lead[] {
  const leads = useResource(api(), "/leads", { params: { query: { booking: "requested", brand: calendar.brand, gmb: gmbParam(useGmbs()), limit: 200 } } });
  useRereadOn(version, leads.reload);
  if (leads.status !== "ok") return [];
  return leads.data.leads.filter((l) => l.location !== null && calendar.places.includes(l.location)).sort((a, b) => (a.created_at ?? "").localeCompare(b.created_at ?? ""));
}

/** "Unbooked leads waiting": who asked for a day, and a Book beside each. */
export function WaitingLeads({ calendar, version, mayBook, onBook }: { calendar: Calendar; version: number; mayBook: boolean; onBook: (lead: Lead) => void }) {
  const t = useT();
  const locale = useLocale();
  const now = useNow();
  const waiting = useWaiting(calendar, version);
  return (
    <section className="flex flex-col gap-3 rounded-lg border border-border p-4 xl:w-80 xl:flex-none">
      <h2 className="flex items-center justify-between font-mono text-xs uppercase tracking-wide text-ink-soft">
        {t("cal.waiting")}
        <span className="tabular-nums">{waiting.length}</span>
      </h2>
      {waiting.length === 0 && <p className="text-sm text-ink-soft">{t("cal.waiting.none")}</p>}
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
                  {c.name ?? l.lead_id} {wish && <span className="text-accent-warn">{t("cal.waiting.wants", { wish })}</span>}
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
