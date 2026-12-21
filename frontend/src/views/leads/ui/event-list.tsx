import { MESSENGERS, PRICING_CURRENCY } from "@evinvest/sites-contract";
import { Badge } from "@evinvest/uikit";

import { ChannelIcon, type LeadEvent, fieldsOf } from "@/entities/lead";
import { useLocale, useT } from "@/shared/i18n";
import { formatCents, formatDateTime } from "@/shared/lib/format";

/** The protos' amounts in minor units of the event's `currency` (`quoted_cents` has none: the price list's). */
const MINOR = new Set(["amount", "billed", "commission", "amount_cents", "quoted_cents"]);

const INSTANT = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}/;

/** The properties worth a glance, as `key: value`, amounts as money and instants in the reader's clock; ids, who entered it and nested objects stay out. */
function summary(properties: Readonly<Record<string, unknown>>, locale: string): string {
  const currency = typeof properties.currency === "string" ? properties.currency : PRICING_CURRENCY;
  return Object.entries(properties)
    .filter(([k, v]) => !/(Id|By)$/.test(k) && k !== "currency" && (typeof v === "string" || typeof v === "number" || typeof v === "boolean"))
    .map(([k, v]) => {
      if (MINOR.has(k) && typeof v === "number") return `${k}: ${formatCents(v, currency, locale)}`;
      if (typeof v === "string" && INSTANT.test(v)) return `${k}: ${formatDateTime(v, locale)}`;
      return `${k}: ${String(v)}`;
    })
    .join(" · ");
}

/**
 * `lead.messaged` in words: "The customer wrote on WhatsApp". The ref it may carry
 * stays in the summary line; a channel the panel does not know leaves the raw line.
 */
function MessagedLine({ properties }: { properties: Readonly<Record<string, unknown>> }) {
  const t = useT();
  const channel = MESSENGERS.find((m) => m === properties.channel);
  if (!channel) return null;
  return (
    <span className="flex items-center gap-1.5 text-ink">
      <ChannelIcon channel={channel} className="size-3.5 shrink-0" />
      {t("event.messaged", { channel: t(`channel.${channel}`) })}
    </span>
  );
}

/** The journal of this lead, oldest first, the manual entries marked (§10a). */
export function EventList({ events }: { events: LeadEvent[] }) {
  const t = useT();
  const locale = useLocale();
  return (
    <ol className="flex flex-col gap-2">
      {events.map((e) => (
        <li key={e.id} className="flex flex-col gap-0.5 border-l-2 border-border pl-3 text-sm">
          <span className="flex flex-wrap items-center gap-2">
            <span className="font-mono text-xs text-ink">{e.type}</span>
            {e.manual && <Badge tone="neutral">{t("leads.manual")}</Badge>}
            <span className="text-xs tabular-nums text-ink-soft">{formatDateTime(e.occurred_at, locale)}</span>
          </span>
          {e.type === "lead.messaged" && <MessagedLine properties={fieldsOf(e.properties)} />}
          {summary(fieldsOf(e.properties), locale) && <span className="wrap-anywhere text-xs text-ink-mid">{summary(fieldsOf(e.properties), locale)}</span>}
        </li>
      ))}
    </ol>
  );
}
