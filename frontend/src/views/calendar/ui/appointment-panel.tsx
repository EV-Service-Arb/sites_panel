import { useResource } from "@evinvest/api/react";
import { Badge, Button, Select, SelectContent, SelectItem, SelectTrigger, SelectValue, Separator, Settled, Skeleton, cn, toast } from "@evinvest/uikit";
import { ArrowLeft, ChevronRight, Clock, Copy, Maximize2, Minimize2, Phone, X } from "lucide-react";
import { type ReactNode, useState } from "react";

import { type Appointment, type Calendar, dayTitle, hhmm, wallOf } from "@/entities/calendar";
import { BookingBadge, type LeadCard, type LeadEvent, type LeadRef, PriceText, contactOf, dialable, fieldsOf, quotedPrice } from "@/entities/lead";
import { RoutingWhy } from "@/entities/routing";
import { useMe } from "@/entities/session";
import { useBookingWrite } from "@/features/manage-booking";
import { api } from "@/shared/api";
import { type MessageKey, useLocale, useT } from "@/shared/i18n";
import { formatMoney } from "@/shared/lib/format";
import { hrefOf } from "@/shared/lib/router";
import { useNow } from "@/shared/lib/use-now";
import { useRereadOn } from "@/shared/lib/use-reread-on";
import { ErrorState } from "@/shared/ui/error-state";

import { useAssign } from "../model/use-assign";
import { BookDialog } from "./book-dialog";

export interface AppointmentPanelProps {
  calendar: Calendar;
  leadRef: LeadRef;
  /** In the board's sheet, or the page it expands to (Figma 18b / 18c). */
  layout: "sheet" | "page";
  /** While held: the link the customer pays the deposit by; null when the board's week holds no such appointment. */
  payUrl: string | null;
  /** As the board read it: its routing why; null when the board's week holds no such appointment. */
  appointment: Appointment | null;
  onLayout: () => void;
  onClose: () => void;
  onChanged: () => void;
}

/** An appointment: who, what they picked, the deposit, its worker and who else could take it, what to do, what happened. */
export function AppointmentPanel(props: AppointmentPanelProps) {
  const [version, setVersion] = useState(0);
  const card = useResource(api(), "/leads/{brand}/{lead}", { params: { path: props.leadRef } });
  useRereadOn(version, card.reload);
  const changed = () => {
    setVersion((v) => v + 1);
    props.onChanged();
  };
  return (
    <Settled loading={card.status === "loading"} skeleton={<Skeleton className="h-96 w-full" />}>
      {card.status === "error" && <ErrorState failure={card.failure} onRetry={card.reload} />}
      {card.status === "ok" && <Body {...props} card={card.data} onChanged={changed} />}
    </Settled>
  );
}

const EVENT_WORDS: Record<string, MessageKey> = {
  "lead.created": "cal.event.created",
  "booking.requested": "cal.event.requested",
  "booking.assigned": "cal.event.assigned",
  "booking.paid": "cal.event.paid",
  "booking.set": "cal.event.set",
  "booking.status_changed": "cal.event.status",
  "booking.cleared": "cal.event.cleared",
  "booking.refunded": "cal.event.refunded",
};

function Body({ calendar, leadRef, layout, payUrl, appointment, onLayout, onClose, onChanged, card }: AppointmentPanelProps & { card: LeadCard }) {
  const t = useT();
  const locale = useLocale();
  const me = useMe();
  const now = useNow(30_000);
  const [moving, setMoving] = useState(false);
  const { lead, events } = card;
  const b = lead.booking;
  const tz = calendar.time_zone;
  const c = contactOf(lead.pii);
  const address = fieldsOf(lead.pii).address;
  const worker = b.worker_id === null ? null : calendar.workers.find((w) => w.worker_id === b.worker_id);
  const status = useBookingWrite(leadRef, onChanged);
  const { busy, assign } = useAssign(onChanged);
  const mayAct = api().mayCall("post", "/leads/{brand}/{lead}/booking/assign", me.permissions);
  const started = b.start_at !== null && Date.parse(b.start_at) <= now;
  const at = (iso: string) => {
    const w = wallOf(iso, tz);
    return `${dayTitle(w.date, locale)} · ${hhmm(w.minutes)}`;
  };
  const slot = b.start_at === null ? null : `${at(b.start_at)}${b.end_at === null ? "" : `–${hhmm(wallOf(b.end_at, tz).minutes)}`}`;
  const requested = events.find((e) => e.type === "booking.requested");
  const assigned = events.findLast((e) => e.type === "booking.assigned");
  const paid = events.findLast((e) => e.type === "booking.paid");
  const refunded = events.some((e) => e.type === "booking.refunded");
  const money = paid === undefined ? null : moneyOf(paid);
  const price = quotedPrice(lead);
  const holdLeft = b.status === "held" && b.hold_until !== null ? Math.max(0, Math.ceil((Date.parse(b.hold_until) - now) / 60_000)) : null;
  const tel = dialable(c.phone);

  const header = (
    <div className="flex flex-col gap-1">
      <div className="flex items-start gap-2">
        {layout === "page" && (
          <Button variant="ghost" size="sm" icon aria-label={t("cal.back")} onClick={onLayout}>
            <ArrowLeft aria-hidden />
          </Button>
        )}
        <h2 className="text-xl font-semibold text-ink">{c.name ?? c.phone ?? lead.lead_id}</h2>
        <BookingBadge booking={b} />
        <span className="ml-auto flex gap-1">
          <Button variant="ghost" size="sm" icon aria-label={t(layout === "sheet" ? "cal.expand" : "cal.collapse")} onClick={onLayout}>
            {layout === "sheet" ? <Maximize2 aria-hidden /> : <Minimize2 aria-hidden />}
          </Button>
          {layout === "page" && (
            <Button variant="ghost" size="sm" icon aria-label={t("cal.close")} onClick={onClose}>
              <X aria-hidden />
            </Button>
          )}
        </span>
      </div>
      {slot && (
        <p className="flex flex-wrap items-center gap-x-1.5 text-sm text-ink">
          <Clock aria-hidden className="size-4 text-ink-soft" />
          <span className="whitespace-nowrap">{slot}</span>
          <span className="text-ink-soft">
            · {calendar.name} · {t("time.min", { n: calendar.settings.duration_minutes })}
          </span>
        </p>
      )}
    </div>
  );

  const customer = (
    <Section title={t("cal.customer")} aside={worker && <Badge tone="neutral" className="normal-case">{t("cal.pii.who", { name: worker.name })}</Badge>}>
      {lead.pii === undefined ? (
        <p className="text-sm text-ink-soft">{t("card.noPii")}</p>
      ) : (
        <div className="flex flex-col gap-2 text-sm text-ink">
          {c.phone && (
            <div className="flex items-center justify-between gap-2">
              <span className="font-mono">{c.phone}</span>
              {tel && (
                <Button asChild variant="outline" size="sm">
                  <a href={`tel:${tel}`}>
                    <Phone aria-hidden />
                    {t("call.call")}
                  </a>
                </Button>
              )}
            </div>
          )}
          {c.email && <span>{c.email}</span>}
          {typeof address === "string" && <span>{address}</span>}
          {c.need && <p className="rounded-md bg-muted p-2">“{c.need}”</p>}
        </div>
      )}
    </Section>
  );

  const picked = (
    <Section title={t("cal.picked")}>
      <Facts
        rows={[
          lead.flow && [t("card.pricing.flow"), t(`flow.${lead.flow}`)],
          lead.estimate_inputs && Object.keys(lead.estimate_inputs).length > 0 && [t("cal.picked.job"), Object.values(lead.estimate_inputs).join(" · ")],
          price !== null && [t("cal.picked.price"), <PriceText key="p" cents={price} className="font-semibold" />],
          [t("cal.picked.page"), `${lead.brand} · ${lead.location ?? t("places.unknown")}`],
          requested && [t("cal.picked.booked"), t(requested.source_kind === "site" ? "cal.picked.onSite" : "cal.picked.byHand", { at: at(requested.occurred_at) })],
        ]}
      />
    </Section>
  );

  const prepay = calendar.settings.prepay;
  const deposit = (paid || holdLeft !== null) && (
    <Section title={t("cal.deposit")}>
      <div className="flex flex-wrap items-center justify-between gap-2 text-sm">
        <span className="flex items-center gap-2">
          {money !== null ? (
            <span className="text-lg font-semibold text-ink">{formatMoney(money.cents, money.currency, locale)}</span>
          ) : (
            prepay && <span className="text-lg font-semibold text-ink">{formatMoney(prepay.amount_cents, prepay.currency, locale)}</span>
          )}
          {refunded ? <Badge tone="neutral">{t("cal.deposit.refunded")}</Badge> : paid ? <Badge tone="positive">{t("cal.deposit.paid")}</Badge> : holdLeft !== null ? <Badge tone="info">{t("cal.deposit.awaiting")}</Badge> : null}
        </span>
        {paid && <span className="text-ink-soft">{at(paid.occurred_at)}</span>}
        {holdLeft !== null && b.hold_until && (
          <span className="text-chart-6">{t("cal.deposit.expires", { at: hhmm(wallOf(b.hold_until, tz).minutes), n: holdLeft })}</span>
        )}
      </div>
      {money !== null && <Facts rows={[[t("cal.deposit.ref"), <span key="r" className="font-mono text-xs">{money.ref}</span>]]} />}
      {holdLeft !== null && worker && <p className="text-sm text-ink-soft">{t("cal.deposit.holdNote", { name: worker.name })}</p>}
      {holdLeft !== null && payUrl !== null && (
        <Button
          variant="outline"
          size="sm"
          className="self-start"
          onClick={() =>
            void navigator.clipboard.writeText(payUrl).then(
              () => toast.positive(t("cal.deposit.copied")),
              (e: unknown) => toast.error(String(e)),
            )
          }
        >
          <Copy aria-hidden />
          {t("cal.deposit.copy")}
        </Button>
      )}
    </Section>
  );

  const why = appointment !== null && b.worker_id !== null && (
    <RoutingWhy calendar={calendar} brand={lead.brand} leadId={lead.lead_id} workerId={b.worker_id} startAt={b.start_at} assigned={appointment.assigned} pick={appointment.pick} byline />
  );
  const workerSection = (b.status === "booked" || b.status === "held") && b.start_at !== null ? (
    <Section title={t("cal.worker")}>
      <Select value={b.worker_id === null ? "" : String(b.worker_id)} onValueChange={(v) => void assign(leadRef, { worker_id: Number(v) })}>
        <SelectTrigger className="w-full" aria-label={t("cal.worker")} disabled={!mayAct || busy}>
          <SelectValue placeholder={t("cal.worker.none")} />
        </SelectTrigger>
        <SelectContent>
          {calendar.workers
            .filter((w) => w.active)
            .map((w) => (
              <SelectItem key={w.worker_id} value={String(w.worker_id)}>
                {w.name}
              </SelectItem>
            ))}
        </SelectContent>
      </Select>
      {assigned && <p className="text-xs text-ink-soft">{t(assigned.source_kind === "booking" ? "cal.given.booking" : "cal.given.operator", { at: at(assigned.occurred_at) })}</p>}
      {why}
      <FreeAlso calendar={calendar} leadRef={leadRef} mayGive={mayAct && !busy} onGive={(id) => void assign(leadRef, { worker_id: id })} />
    </Section>
  ) : (
    why && <Section title={t("cal.worker")}>{why}</Section>
  );

  const actions = mayAct && (
    <div className="flex flex-col gap-1">
      <div className="flex flex-wrap items-center gap-2">
        {(b.status === "booked" || b.status === "held") && (b.provider === "native" || b.provider === "manual") && (
          <Button variant="outline" size="sm" onClick={() => setMoving(true)}>
            {t("cal.move")}
          </Button>
        )}
        {b.status === "booked" && (
          <>
            <Button variant="outline" size="sm" disabled={!started || status.busy} onClick={() => void status.run("done", { status: "done" })}>
              {t("booking.action.done")}
            </Button>
            <Button variant="outline" size="sm" disabled={!started || status.busy} onClick={() => void status.run("no_show", { status: "no_show" })}>
              {t("booking.action.no_show")}
            </Button>
          </>
        )}
        {(b.status === "booked" || b.status === "held") && (
          <Button variant="ghost" size="sm" className="ml-auto text-accent-error" disabled={status.busy} onClick={() => void status.run("canceled", { status: "canceled" })}>
            <X aria-hidden />
            {t("booking.action.canceled")}
          </Button>
        )}
      </div>
      {b.status === "booked" && !started && <p className="text-xs text-ink-soft">{t("cal.closeAfterStart")}</p>}
    </div>
  );

  const leadLink = (
    <a href={hrefOf({ view: "leads", params: { lead: [lead.brand, lead.lead_id] } })} className="flex items-center justify-between rounded-md border border-border p-3 text-sm hover:bg-hover">
      <span className="flex flex-col">
        <span className="text-ink">{t("cal.lead", { id: lead.lead_id })}</span>
        <span className="text-xs text-ink-soft">{t("cal.lead.where")}</span>
      </span>
      <ChevronRight aria-hidden className="size-4" />
    </a>
  );

  const history = (
    <Section title={t("cal.history")}>
      <ol className="flex flex-col gap-2">
        {events.toReversed().map((e) => (
          <EventRow key={e.id} event={e} at={at(e.occurred_at)} calendar={calendar} />
        ))}
      </ol>
    </Section>
  );

  const move = moving && b.start_at !== null && <BookDialog calendar={calendar} target={{ move: lead }} today={wallOf(now, tz).date} onClose={() => setMoving(false)} onBooked={onChanged} />;

  if (layout === "sheet")
    return (
      <div className="flex flex-col gap-4">
        {header}
        {customer}
        {picked}
        {deposit}
        {workerSection}
        {actions}
        {leadLink}
        <Separator />
        {history}
        {move}
      </div>
    );
  return (
    <div className="flex flex-col gap-6 p-6">
      {header}
      <div className="grid gap-6 lg:grid-cols-2 lg:items-start">
        <div className="flex flex-col gap-4 rounded-lg border border-border p-4">
          {customer}
          {picked}
          {deposit}
        </div>
        <div className="flex flex-col gap-4 rounded-lg border border-border p-4">
          {workerSection}
          {actions}
          {leadLink}
          {history}
        </div>
      </div>
      {move}
    </div>
  );
}

/** A `booking.paid`'s money, as the panel journals it. */
function moneyOf(e: LeadEvent): { cents: number; currency: string; ref: string } {
  const p = fieldsOf(e.properties);
  if (typeof p.amountCents !== "number" || typeof p.currency !== "string" || typeof p.externalRef !== "string") throw new Error(`${e.id}: a booking.paid without its money`);
  return { cents: p.amountCents, currency: p.currency, ref: p.externalRef };
}

/** "At 14:00 also": the calendar's others with nothing over the slot, each given it in one click. */
function FreeAlso({ calendar, leadRef, mayGive, onGive }: { calendar: Calendar; leadRef: LeadRef; mayGive: boolean; onGive: (worker: number) => void }) {
  const t = useT();
  const free = useResource(api(), "/calendars/{id}/appointments/{brand}/{lead}/free", { params: { path: { id: calendar.id, ...leadRef }, query: {} } });
  if (free.status === "error") return <ErrorState failure={free.failure} onRetry={free.reload} />;
  if (free.status !== "ok") return null;
  if (free.data.workers.length === 0) return <p className="text-xs text-ink-soft">{t("cal.free.noOther")}</p>;
  return (
    <div className="flex flex-col gap-1">
      <span className="text-xs text-ink-soft">{t("cal.free.also", { time: hhmm(wallOf(free.data.start_at, calendar.time_zone).minutes) })}</span>
      <ul className="flex flex-col gap-1 text-sm">
        {free.data.workers.map((w) => (
          <li key={w.worker_id} className="flex items-center justify-between gap-2">
            <span className="text-ink">
              {w.name} <span className={cn("text-xs", w.fits ? "text-positive-ink" : "text-accent-warn")}>{t(w.fits ? "cal.free.fits" : "cal.free.past")}</span>
            </span>
            {mayGive && (
              <Button variant="ghost" size="sm" aria-label={t("cal.give.to", { name: w.name })} onClick={() => onGive(w.worker_id)}>
                {t("cal.give")}
              </Button>
            )}
          </li>
        ))}
      </ul>
    </div>
  );
}

function EventRow({ event, at, calendar }: { event: LeadEvent; at: string; calendar: Calendar }) {
  const t = useT();
  const p = fieldsOf(event.properties);
  const word = EVENT_WORDS[event.type];
  const worker = typeof p.workerId === "number" ? calendar.workers.find((w) => w.worker_id === p.workerId) : undefined;
  const detail = event.type === "booking.assigned" && worker ? worker.name : typeof p.status === "string" ? p.status : null;
  return (
    <li className="grid grid-cols-(--grid-calendar-event) gap-2 text-sm">
      <span className="font-mono text-xs text-ink-soft">{at}</span>
      <span className="text-ink">
        {word === undefined ? <span className="font-mono text-xs">{event.type}</span> : t(word)}
        {detail && <span className="text-ink-soft"> · {detail}</span>}
      </span>
    </li>
  );
}

function Section({ title, aside, children }: { title: string; aside?: ReactNode; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-2">
      <h3 className="flex items-center justify-between font-mono text-xs uppercase tracking-wide text-ink-soft">
        {title}
        {aside}
      </h3>
      {children}
    </section>
  );
}

function Facts({ rows }: { rows: (false | null | undefined | 0 | "" | [string, ReactNode])[] }) {
  return (
    <dl className="grid grid-cols-(--grid-place-field) gap-x-4 gap-y-1 text-sm">
      {rows
        .filter((r): r is [string, ReactNode] => Array.isArray(r))
        .map(([label, value]) => (
          <div key={label} className="contents">
            <dt className="text-ink-soft">{label}</dt>
            <dd className="min-w-0 wrap-anywhere text-ink">{value}</dd>
          </div>
        ))}
    </dl>
  );
}
