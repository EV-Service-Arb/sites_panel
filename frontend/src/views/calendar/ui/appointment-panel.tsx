import { useResource } from "@evinvest/api/react";
import { Button, Dialog, DialogContent, DialogHeader, DialogTitle, Popover, PopoverContent, PopoverTrigger, Settled, Skeleton, cn, toast } from "@evinvest/uikit";
import { ArrowLeft, ArrowRightLeft, CalendarClock, Copy, Euro, Link2, MapPin, Maximize2, MessageSquare, Minimize2, Phone, User, X } from "lucide-react";
import { type ReactNode, useState } from "react";

import { type Appointment, type Calendar, dayTitle, hhmm, wallOf } from "@/entities/calendar";
import { type LeadCard, type LeadEvent, type LeadRef, contactOf, dialable, fieldsOf } from "@/entities/lead";
import { RoutingWhy } from "@/entities/routing";
import { useMe } from "@/entities/session";
import { type JobPhoto, type PaymentMethod, PhotoTile } from "@/entities/job";
import { NoShowCall } from "@/features/decide-no-show";
import { ExtendHold } from "@/features/extend-hold";
import { useBookingWrite } from "@/features/manage-booking";
import { PaymentForm, takesPayment } from "@/features/record-payment";
import { api } from "@/shared/api";
import { type T, useLocale, useT } from "@/shared/i18n";
import { formatCents, formatMoney } from "@/shared/lib/format";
import { useNow } from "@/shared/lib/use-now";
import { useRereadOn } from "@/shared/lib/use-reread-on";
import { ErrorState } from "@/shared/ui/error-state";

import { type Target, type Verdict, verdictOf } from "../model/rules";
import { type Step, callsOf, photosOf, timelineOf } from "../model/timeline";
import type { Dragged } from "../model/use-place";
import { unclosed } from "./appointment-block";
import { Countdown, Tag, type Tone, WorkerAvatar } from "./parts";
import { StartsPicker } from "./starts-picker";

export interface AppointmentPanelProps {
  calendar: Calendar;
  leadRef: LeadRef;
  /** As the board read it: its routing why and pay link; null when the board's window holds no such appointment. */
  appointment: Appointment | null;
  appointments: readonly Appointment[];
  /** In the board's sheet, or the page it expands to. */
  layout: "sheet" | "page";
  onLayout: () => void;
  onClose: () => void;
  onChanged: () => void;
  /** Null: the caller may not book. */
  onPlace: ((d: Dragged, at: Target, verdict: Verdict) => void) | null;
}

/** A job (Figma D4): who, where, its worker and money, what to do, and its lead → job timeline. */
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

const STATUS_TONE: Record<string, Tone> = { booked: "neutral", held: "trace", done: "positive", no_show: "error", canceled: "neutral", requested: "warn", none: "neutral", unclosed: "warn" };

function Body({ calendar, leadRef, appointment, appointments, layout, onLayout, onClose, onChanged, onPlace, card }: AppointmentPanelProps & { card: LeadCard }) {
  const t = useT();
  const locale = useLocale();
  const me = useMe();
  const now = useNow(30_000);
  const [moving, setMoving] = useState(false);
  const [paying, setPaying] = useState(false);
  const { lead, events } = card;
  const b = lead.booking;
  const tz = calendar.time_zone;
  const c = contactOf(lead.pii);
  const address = fieldsOf(lead.pii).address;
  const worker = b.worker_id === null ? null : (calendar.workers.find((w) => w.worker_id === b.worker_id) ?? null);
  const status = useBookingWrite(leadRef, onChanged);
  const mayAct = api().mayCall("post", "/leads/{brand}/{lead}/booking/assign", me.permissions);
  const started = b.start_at !== null && Date.parse(b.start_at) <= now;
  const open = b.status === "booked" || b.status === "held";
  const native = b.provider === "native" || b.provider === "manual";
  const isUnclosed = appointment !== null && unclosed(appointment, now);
  const tel = dialable(c.phone);
  const paid = events.findLast((e) => e.type === "booking.paid");
  const deposit = paid === undefined ? null : moneyOf(paid);
  const refunded = paid !== undefined && events.some((e) => e.type === "booking.refunded" && fieldsOf(e.properties).externalRef === fieldsOf(paid.properties).externalRef); // a stray payment's refund is not this deposit's
  const start = b.start_at === null ? null : wallOf(b.start_at, tz);
  const slot = start === null ? null : `${dayTitle(start.date, locale)} · ${hhmm(start.minutes)}${b.end_at === null ? "" : `–${hhmm(wallOf(b.end_at, tz).minutes)}`}`;
  const d: Dragged | null = appointment === null ? null : { kind: "appt", appt: appointment };
  const city = tz.split("/").at(-1)?.replace(/_/g, " ") ?? tz;

  const money = [
    deposit !== null && t(refunded ? "cal.sheet.depositRefunded" : "cal.sheet.depositPaid", { amount: formatMoney(deposit.cents, deposit.currency, locale) }),
    lead.paid_at !== null ? t("cal.sheet.paid") : lead.quoted_cents !== null && t("cal.sheet.toCollect", { amount: formatCents(lead.quoted_cents, "EUR", locale) }),
  ].filter(Boolean);

  const header = (
    <div className="flex items-center gap-2">
      {layout === "page" && (
        <Button variant="ghost" size="sm" icon aria-label={t("cal.back")} onClick={onLayout}>
          <ArrowLeft aria-hidden />
        </Button>
      )}
      <Tag tone={STATUS_TONE[isUnclosed ? "unclosed" : b.status] ?? "neutral"}>{isUnclosed ? t("cal.sheet.unclosed") : t(`booking.status.${b.status}`)}</Tag>
      {slot && <span className="font-mono text-xs text-ink-mid">{slot}</span>}
      {b.status === "held" && b.hold_until !== null && <Countdown until={b.hold_until} />}
      {mayAct && b.status === "held" && b.hold_until !== null && b.start_at !== null && (
        <ExtendHold brand={lead.brand} lead={lead.lead_id} holdUntil={b.hold_until} startAt={b.start_at} now={now} onMoved={onChanged} />
      )}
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
  );

  const facts = (
    <dl className="flex flex-col gap-1.5 rounded-lg border border-border bg-card p-3 text-sm">
      <Fact icon={<Phone />} label={t("cal.sheet.client")} value={c.phone ?? t("card.noPii")} action={tel && <a href={`tel:${tel}`}>{t("call.call")}</a>} />
      {typeof address === "string" && <Fact icon={<MapPin />} label={t("cal.sheet.where")} value={address} action={<a href={`https://www.openstreetmap.org/search?query=${encodeURIComponent(address)}`} target="_blank" rel="noreferrer">{t("cal.sheet.map")}</a>} />}
      {typeof address !== "string" && lead.postal_code !== null && <Fact icon={<MapPin />} label={t("cal.sheet.where")} value={lead.postal_code} action={null} />}
      {worker !== null && <WorkerFact calendar={calendar} worker={worker.worker_id} />}
      {money.length > 0 && <Fact icon={<Euro />} label={t("cal.sheet.money")} value={money.join(" · ")} action={null} />}
      <Fact icon={<Link2 />} label={t("cal.sheet.from")} value={[lead.location, lead.channel && t(`channel.${lead.channel}`), lead.flow && t(`flow.${lead.flow}`)].filter(Boolean).join(" → ")} action={null} />
    </dl>
  );

  const actions = mayAct && (
    <div className="flex flex-wrap items-center gap-2">
      {open && native && d !== null && onPlace !== null && (
        <>
          <Button variant="outline" size="sm" onClick={() => setMoving(true)}>
            <CalendarClock aria-hidden />
            {t("cal.move")}
          </Button>
          <Reassign calendar={calendar} appointments={appointments} appt={d.appt} now={now} onPick={(at, v) => onPlace(d, at, v)} />
        </>
      )}
      {tel && (
        <Button asChild variant="outline" size="sm">
          <a href={`sms:${tel}`}>
            <MessageSquare aria-hidden />
            {t("cal.sheet.text")}
          </a>
        </Button>
      )}
      {b.status === "booked" && started && (
        <>
          <Button variant="outline" size="sm" disabled={status.busy} onClick={() => void status.run("done", { status: "done" })}>
            {t("booking.action.done")}
          </Button>
          <Button variant="outline" size="sm" disabled={status.busy} onClick={() => void status.run("no_show", { status: "no_show" })}>
            {t("booking.action.no_show")}
          </Button>
        </>
      )}
      {b.status === "done" && lead.paid_at === null && takesPayment(lead.stage) && (
        <Button variant="outline" size="sm" onClick={() => setPaying((p) => !p)}>
          <Euro aria-hidden />
          {t("payment.submit")}
        </Button>
      )}
      {b.status === "held" && appointment?.pay_url && (
        <Button
          variant="outline"
          size="sm"
          onClick={() =>
            void navigator.clipboard.writeText(appointment.pay_url as string).then(
              () => toast.positive(t("cal.deposit.copied")),
              (e: unknown) => toast.error(String(e)),
            )
          }
        >
          <Copy aria-hidden />
          {t("cal.deposit.copy")}
        </Button>
      )}
      {open && (
        <Button variant="outline" size="sm" className="border-button-danger-border text-button-danger-ink" disabled={status.busy} onClick={() => void status.run("canceled", { status: "canceled" })}>
          <X aria-hidden />
          {t("booking.action.canceled")}
        </Button>
      )}
    </div>
  );

  const body = (
    <div className={cn("flex flex-col gap-4", layout === "page" && "mx-auto w-full max-w-3xl p-6")}>
      {header}
      <div className="flex flex-col gap-1">
        <h2 className="text-xl font-semibold text-ink">{c.name ?? c.phone ?? lead.lead_id}</h2>
        {c.need && <p className="text-sm text-ink-mid">{c.need}</p>}
      </div>
      {facts}
      {actions}
      {mayAct && b.status === "no_show" && b.no_show_decision === null && (
        <NoShowCall
          brand={lead.brand}
          lead={lead.lead_id}
          told={noShowTold(card, worker?.name ?? null, tz, t)}
          deposit={b.deposit === null ? null : { cents: b.deposit.amount_cents, currency: b.deposit.currency }}
          onRebook={d !== null && onPlace !== null ? () => setMoving(true) : null}
          onDecided={onChanged}
        />
      )}
      {paying && <PaymentForm lead={lead} onSaved={() => (setPaying(false), onChanged())} />}
      <section className="flex flex-col gap-3">
        <h3 className="flex items-center justify-between font-mono text-caption tracking-wide text-ink-faint uppercase">
          {t("cal.sheet.timeline")}
          <span className="normal-case">{t("cal.sheet.times", { city })}</span>
        </h3>
        <Timeline steps={timelineOf(card)} calendar={calendar} appointment={appointment} card={card} today={wallOf(now, tz).date} />
      </section>
      {moving && d !== null && onPlace !== null && (
        <Dialog open onOpenChange={(o) => !o && setMoving(false)}>
          <DialogContent>
            <DialogHeader>
              <DialogTitle>{t("cal.move.title")}</DialogTitle>
            </DialogHeader>
            <StartsPicker
              calendar={calendar}
              appointments={appointments}
              placing={d.appt}
              now={now}
              onPick={(at, v) => {
                setMoving(false);
                onPlace(d, at, v);
              }}
            />
          </DialogContent>
        </Dialog>
      )}
    </div>
  );
  return body;
}

function Fact({ icon, label, value, action }: { icon: ReactNode; label: string; value: ReactNode; action: ReactNode }) {
  return (
    <div className="flex items-center gap-2">
      <span aria-hidden className="text-ink-faint [&>svg]:size-3.5">
        {icon}
      </span>
      <dt className="w-20 flex-none text-ink-soft">{label}</dt>
      <dd className="min-w-0 flex-1 truncate text-ink">{value}</dd>
      {action && <span className="flex-none text-sm text-primary-ink hover:underline">{action}</span>}
    </div>
  );
}

/** "Worker  Yanis Benali · 06 98 76 54 32  Call": the worker's own phone, from their record. */
function WorkerFact({ calendar, worker }: { calendar: Calendar; worker: number }) {
  const t = useT();
  const w = useResource(api(), "/workers/{id}", { params: { path: { id: worker } } });
  const name = calendar.workers.find((x) => x.worker_id === worker)?.name ?? String(worker);
  const phone = w.status === "ok" ? w.data.phone : null;
  const tel = dialable(phone);
  return <Fact icon={<User />} label={t("cal.worker")} value={[name, phone].filter(Boolean).join(" · ")} action={tel && <a href={`tel:${tel}`}>{t("call.call")}</a>} />;
}

/** The same start with another worker, each judged as a drop on their lane would be. */
function Reassign({ calendar, appointments, appt, now, onPick }: { calendar: Calendar; appointments: readonly Appointment[]; appt: Appointment; now: number; onPick: (at: Target, v: Verdict) => void }) {
  const t = useT();
  const [open, setOpen] = useState(false);
  const b = appt.booking;
  if (b.start_at === null) throw new Error(`${appt.lead_id}: a slot to reassign has a start`);
  const at = wallOf(b.start_at, calendar.time_zone);
  const others = calendar.workers.filter((w) => w.active && w.worker_id !== b.worker_id);
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>
        <Button variant="outline" size="sm">
          <ArrowRightLeft aria-hidden />
          {t("cal.sheet.reassign")}
        </Button>
      </PopoverTrigger>
      <PopoverContent align="start" className="flex w-72 flex-col gap-1 p-2">
        {others.length === 0 && <p className="p-2 text-sm text-ink-soft">{t("cal.free.noOther")}</p>}
        {others.map((w) => {
          const target = { worker: w.worker_id, date: at.date, minutes: at.minutes };
          const v = verdictOf(calendar, appointments, appt, target, now);
          return (
            <button
              key={w.worker_id}
              type="button"
              disabled={v.kind === "busy" || v.kind === "skipped"}
              onClick={() => {
                setOpen(false);
                onPick(target, v);
              }}
              className="flex items-center gap-2 rounded-md p-2 text-left text-sm hover:bg-hover disabled:opacity-50"
            >
              <WorkerAvatar calendar={calendar} worker={w.worker_id} />
              <span className="flex-1 text-ink">{w.name}</span>
              <span className={cn("text-xs", v.kind === "fits" ? "text-positive-ink" : v.kind === "ask" ? "text-accent-warn" : "text-accent-error")}>
                {v.kind === "fits" ? t("cal.ghost.fits") : v.kind === "ask" ? t(`cal.ghost.${v.asks[0]?.kind ?? "hours"}`) : t("cal.sheet.busy")}
              </span>
            </button>
          );
        })}
      </PopoverContent>
    </Popover>
  );
}

/** A `booking.paid`'s money, as the panel journals it. */
function moneyOf(e: LeadEvent): { cents: number; currency: string } {
  const p = fieldsOf(e.properties);
  if (typeof p.amountCents !== "number" || typeof p.currency !== "string") throw new Error(`${e.id}: a booking.paid without its money`);
  return { cents: p.amountCents, currency: p.currency };
}

/** "Marc waited 09:02 → 09:20, called twice from the app": what the worker reported of a no-show, and their note. */
function noShowTold({ events }: LeadCard, worker: string | null, tz: string, t: T): string {
  const closing = events.findLast((e) => e.type === "booking.status_changed" && fieldsOf(e.properties).status === "no_show");
  if (closing === undefined) throw new Error("a no-show without its booking.status_changed");
  const arrived = events.slice(0, events.indexOf(closing)).findLast((e) => e.type === "booking.progressed" && fieldsOf(e.properties).step === "on_site");
  const at = (e: LeadEvent) => hhmm(wallOf(e.occurred_at, tz).minutes);
  const calls = callsOf(events, closing).length;
  const note = fieldsOf(closing.pii).note;
  return [
    arrived === undefined
      ? t("noShow.marked", { at: at(closing) })
      : t("noShow.waited", { name: worker ?? t("noShow.theWorker"), from: at(arrived), to: at(closing), minutes: Math.round((Date.parse(closing.occurred_at) - Date.parse(arrived.occurred_at)) / 60_000) }),
    calls > 0 && t("noShow.calls", { n: calls }),
    typeof note === "string" && `“${note}”`,
  ]
    .filter(Boolean)
    .join(" ");
}

/** The lead → job steps, taken ones filled, the ones to come hollow. */
function Timeline({ steps, calendar, appointment, card, today }: { steps: Step[]; calendar: Calendar; appointment: Appointment | null; card: LeadCard; today: string }) {
  const t = useT();
  const locale = useLocale();
  const tz = calendar.time_zone;
  const lastAssigned = steps.findLastIndex((s) => s.kind === "assigned" && s.event !== null);
  const nameOf = (id: unknown) => (typeof id === "number" ? (calendar.workers.find((w) => w.worker_id === id)?.name.split(" ")[0] ?? String(id)) : null);
  const when = (iso: unknown) => {
    if (typeof iso !== "string") return null;
    const w = wallOf(iso, tz);
    return `${new Date(`${w.date}T00:00:00Z`).toLocaleDateString(locale, { weekday: "short", timeZone: "UTC" })} ${hhmm(w.minutes)}`;
  };
  const words = (s: Step, i: number): { title: string; detail: string | null; extra?: ReactNode } => {
    const p = s.event === null ? {} : fieldsOf(s.event.properties);
    switch (s.kind) {
      case "created":
        return { title: t("cal.step.created"), detail: [card.lead.location, card.lead.channel && t(`channel.${card.lead.channel}`)].filter(Boolean).join(" · ") || null };
      case "requested":
        return { title: t("cal.step.requested"), detail: [card.lead.booking.preferred_date && dayTitle(card.lead.booking.preferred_date, locale), card.lead.booking.preferred_part && t(`booking.part.${card.lead.booking.preferred_part}`)].filter(Boolean).join(" ") || null };
      case "assigned": {
        const b = card.lead.booking;
        const extra =
          i === lastAssigned && appointment !== null && b.worker_id !== null ? (
            <RoutingWhy calendar={calendar} brand={card.lead.brand} leadId={card.lead.lead_id} workerId={b.worker_id} startAt={b.start_at} assigned={appointment.assigned} pick={appointment.pick} byline />
          ) : undefined;
        if (s.event === null) return { title: t("cal.step.assign"), detail: null };
        return { title: t("cal.step.assigned", { name: nameOf(p.workerId) ?? "—", when: when(p.startAt) ?? "" }), detail: extra === undefined ? t(s.event.source_kind === "booking" || s.event.source_kind === "site" ? "cal.step.bySite" : "cal.step.byOperator") : null, extra };
      }
      case "set":
        return { title: t("cal.step.set", { when: when(p.startAt) ?? "" }), detail: null };
      case "paid":
        return s.event === null ? { title: t("cal.step.deposit"), detail: null } : { title: t("cal.step.paid", { amount: formatMoney(moneyOf(s.event).cents, moneyOf(s.event).currency, locale) }), detail: t("cal.step.paidDetail") };
      case "refunded":
        return { title: t("cal.step.refunded"), detail: null };
      case "cleared":
        return { title: t("cal.step.cleared"), detail: null };
      case "hold_moved":
        return { title: t("cal.step.holdMoved", { when: when(p.holdUntil) ?? "" }), detail: null };
      case "on_the_way":
        return { title: t("cal.step.onTheWay"), detail: typeof p.etaAt === "string" ? t("cal.step.eta", { at: hhmm(wallOf(p.etaAt, tz).minutes) }) : null };
      case "on_site":
        return { title: t("cal.step.onSite"), detail: null };
      case "done":
      case "no_show": {
        if (s.event === null) return { title: t("cal.step.done"), detail: t("cal.step.doneNext") };
        const photos = photosOf(card.events, s.event);
        const note = fieldsOf(s.event.pii).note;
        const title = t(s.kind === "done" ? "cal.step.done" : "cal.step.noShow");
        return {
          title: photos.length === 0 ? title : t("cal.step.withPhotos", { step: title, n: photos.length }),
          detail: typeof note === "string" ? note : null,
          extra: photos.length > 0 && (
            <div className="mt-1 grid w-60 grid-cols-3 gap-2">
              {photos.map((ph) => (
                <PhotoTile
                  key={ph.id}
                  photo={{ id: ph.id, role: ph.role as JobPhoto["role"], uploaded_at: ph.at, purged: false }}
                  src={api().url("/leads/{brand}/{lead}/photos/{photo}", { path: { brand: card.lead.brand, lead: card.lead.lead_id, photo: ph.id } }).href}
                  at={hhmm(wallOf(ph.at, tz).minutes)}
                />
              ))}
            </div>
          ),
        };
      }
      case "decided":
        return s.event === null
          ? { title: t("cal.step.yourCall"), detail: t(card.lead.booking.deposit === null ? "cal.step.yourCallRebook" : "cal.step.yourCallNext") }
          : { title: t(p.decision === "refund" ? "cal.step.decidedRefund" : "cal.step.decidedClose"), detail: null };
      case "canceled":
        return { title: t("cal.step.canceled"), detail: null };
      case "payment":
        return s.event === null
          ? { title: t("cal.step.payment"), detail: card.lead.quoted_cents === null ? t("cal.step.paymentNext") : t("cal.step.paymentNextAmount", { amount: formatCents(card.lead.quoted_cents, "EUR", locale) }) }
          : {
              title: t("cal.step.paymentDone", { amount: typeof p.billed === "number" && typeof p.currency === "string" ? formatMoney(p.billed, p.currency, locale) : "" }),
              detail: typeof p.method === "string" ? t(`payment.method.${p.method as PaymentMethod}`) : null,
            };
    }
  };
  return (
    <ol className="flex flex-col">
      {steps.map((s, i) => {
        const w = words(s, i);
        const taken = s.event !== null;
        const at = s.event === null ? null : wallOf(s.event.occurred_at, tz);
        return (
          <li key={s.event?.id ?? `next/${s.kind}`} className="relative flex gap-3 pb-4 last:pb-0">
            {i < steps.length - 1 && <span aria-hidden className={cn("absolute top-3 bottom-0 left-1.25 w-px", taken && steps[i + 1]?.event !== null ? "bg-primary" : "bg-border")} />}
            <span aria-hidden className={cn("relative mt-1 size-2.75 flex-none rounded-full border-2", taken ? "border-primary bg-primary" : "border-ink-faint bg-background")} />
            <span className="flex min-w-0 flex-col gap-0.5">
              <span className={cn("text-sm", taken ? "text-ink" : "text-ink-soft")}>
                {w.title}
                <span className="ml-2 font-mono text-caption text-ink-faint">{at === null ? "–" : `${at.date === today ? "" : `${dayTitle(at.date, locale)} · `}${hhmm(at.minutes)}`}</span>
              </span>
              {w.detail && <span className="text-xs text-ink-soft">{w.detail}</span>}
              {w.extra}
            </span>
          </li>
        );
      })}
    </ol>
  );
}
