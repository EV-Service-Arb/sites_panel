import { useResource } from "@evinvest/api/react";
import { Button, Count, Input, cn } from "@evinvest/uikit";
import { Ban, Clock, Euro, GripVertical, Hourglass, Phone, TriangleAlert } from "lucide-react";
import { type ReactNode, useState } from "react";

import { type Appointment, type Calendar, hhmm, wallOf } from "@/entities/calendar";
import { type Lead, contactOf, dialable } from "@/entities/lead";
import { api } from "@/shared/api";
import { useLocale, useT } from "@/shared/i18n";
import { formatCents, formatMoney } from "@/shared/lib/format";
import { useNow } from "@/shared/lib/use-now";

import { type Need, lateBy } from "../model/needs";
import type { Target, Verdict } from "../model/rules";
import type { Dragged } from "../model/use-place";
import { matches } from "../model/use-waiting";
import { Countdown, useWish, waitText } from "./parts";
import { Reassign } from "./reassign";

export interface RailsProps {
  calendar: Calendar;
  needs: Need[];
  waiting: Lead[];
  held: Appointment[];
  appointments: readonly Appointment[];
  now: number;
  dragged: Dragged | null;
  onDrag: ((d: Dragged | null) => void) | null;
  onPlace: ((d: Dragged, at: Target, v: Verdict) => void) | null;
  onOpen: (a: Appointment) => void;
  onPick: (lead: Lead) => void;
  onUnschedule: (a: Appointment) => void;
}

/** The board's left rail (Figma D1): what needs the operator, the leads waiting for a slot, the slots held for a deposit. */
export function Rails({ calendar, needs, waiting, held, appointments, now, dragged, onDrag, onPlace, onOpen, onPick, onUnschedule }: RailsProps) {
  const t = useT();
  const notice = calendar.settings.notice_minutes * 60_000;
  const late = waiting.filter((l) => l.created_at !== null && now - Date.parse(l.created_at) > notice).length;
  const moving = dragged?.kind === "appt" ? dragged.appt : null;
  const [query, setQuery] = useState("");
  return (
    <aside className="flex w-75 flex-none flex-col gap-5 overflow-y-auto border-r border-border p-3">
      <Section title={t("cal.needs")} count={needs.length}>
        {needs.length === 0 && <p className="text-xs text-ink-soft">{t("cal.needs.none")}</p>}
        {needs.map((n) => (
          <NeedCard key={`${n.kind}/${n.appt.brand}/${n.appt.lead_id}`} need={n} calendar={calendar} appointments={appointments} onPlace={onPlace} onOpen={() => onOpen(n.appt)} />
        ))}
      </Section>
      <Section title={t("cal.waiting")} count={waiting.length}>
        <p className="-mt-1 text-xs text-ink-soft">{t("cal.waiting.line", { late, notice: hoursText(calendar.settings.notice_minutes) })}</p>
        {moving !== null && (
          <div
            role="presentation"
            className="rounded-md border border-dashed border-tint-warn-edge bg-tint-warn-wash p-3 text-xs text-accent-warn"
            onDragOver={(e) => e.preventDefault()}
            onDrop={(e) => {
              e.preventDefault();
              onUnschedule(moving);
              onDrag?.(null);
            }}
          >
            {t("cal.unschedule.drop")}
          </div>
        )}
        {waiting.length > 5 && <Input value={query} onChange={(e) => setQuery(e.target.value)} placeholder={t("cal.cell.search")} aria-label={t("cal.cell.search")} className="h-8" />}
        {waiting.length === 0 && <p className="text-xs text-ink-soft">{t("cal.waiting.none")}</p>}
        {waiting.filter((l) => matches(l, query)).map((l) => (
          <WaitingCard key={`${l.brand}/${l.lead_id}`} lead={l} calendar={calendar} now={now} late={l.created_at !== null && now - Date.parse(l.created_at) > notice} dragged={dragged?.kind === "lead" && dragged.lead.lead_id === l.lead_id && dragged.lead.brand === l.brand} onDrag={onDrag} onPick={() => onPick(l)} />
        ))}
      </Section>
      {held.length > 0 && (
        <Section title={t("cal.held")} count={held.length}>
          {held.map((a) => (
            <HeldCard key={`${a.brand}/${a.lead_id}`} appt={a} calendar={calendar} onDrag={onDrag} onOpen={() => onOpen(a)} />
          ))}
        </Section>
      )}
    </aside>
  );
}

const hoursText = (minutes: number) => (minutes % 60 === 0 ? `${minutes / 60} h` : `${minutes} min`);

function Section({ title, count, children }: { title: string; count: number; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-2.5">
      <h2 className="flex items-center gap-2 text-sm font-semibold text-ink">
        {title}
        <Count count={count} />
      </h2>
      {children}
    </section>
  );
}

const NEED_LOOK = {
  late: { icon: Clock, frame: "border-tint-warn-edge bg-tint-warn-wash", ink: "text-accent-warn" },
  unclosed: { icon: TriangleAlert, frame: "border-tint-warn-edge bg-tint-warn-wash", ink: "text-accent-warn" },
  no_show: { icon: Ban, frame: "border-tint-error-edge bg-tint-error-wash", ink: "text-accent-error" },
  unpaid: { icon: Euro, frame: "border-tint-warn-edge bg-tint-warn-wash", ink: "text-accent-warn" },
} as const;

/** "Sophie Garnier · Marc 09:00 — no-show · decide the deposit — Open"; a late job is acted on from the card (Figma D1). */
export function NeedCard({ need, calendar, appointments, onPlace, onOpen }: { need: Need; calendar: Calendar; appointments: readonly Appointment[]; onPlace: ((d: Dragged, at: Target, v: Verdict) => void) | null; onOpen: () => void }) {
  const t = useT();
  const locale = useLocale();
  const { appt } = need;
  const b = appt.booking;
  const c = contactOf(appt.pii);
  const look = NEED_LOOK[need.kind];
  const now = useNow(30_000);
  const worker = calendar.workers.find((w) => w.worker_id === b.worker_id)?.name.split(" ")[0];
  const start = b.start_at === null ? "" : hhmm(wallOf(b.start_at, calendar.time_zone).minutes);
  const line =
    need.kind === "late"
      ? t(b.progress?.step === "on_the_way" ? "cal.need.lateOnTheWay" : "cal.need.late", { min: lateBy(appt, now) ?? 0 })
      : need.kind === "unclosed"
      ? t("cal.need.unclosed", { time: b.end_at === null ? "" : hhmm(wallOf(b.end_at, calendar.time_zone).minutes) })
      : need.kind === "no_show"
        ? t(calendar.settings.prepay === null ? "cal.need.noShow" : "cal.need.noShowDeposit")
        : appt.quoted_cents === null
          ? t("cal.need.unpaid")
          : t("cal.need.unpaidAmount", { amount: formatCents(appt.quoted_cents, "EUR", locale) });
  const Icon = look.icon;
  return (
    <div className={cn("flex flex-wrap items-center gap-2.5 rounded-md border px-3 py-2.5", look.frame)}>
      <Icon aria-hidden className={cn("size-4 flex-none", look.ink)} />
      <button type="button" onClick={onOpen} className="flex min-w-0 flex-1 flex-col text-left">
        <span className="truncate text-sm font-medium text-ink">{[c.name ?? c.phone ?? appt.lead_id, [worker, start].filter(Boolean).join(" ")].filter(Boolean).join(" · ")}</span>
        <span className={cn("truncate text-xs", look.ink)}>{line}</span>
      </button>
      {need.kind === "late" ? (
        <div className="flex basis-full justify-end gap-1.5">
          {b.worker_id !== null && <CallWorker worker={b.worker_id} name={worker ?? String(b.worker_id)} />}
          {onPlace !== null && <Reassign calendar={calendar} appointments={appointments} appt={appt} now={now} onPick={(at, v) => onPlace({ kind: "appt", appt }, at, v)} />}
        </div>
      ) : (
        <Button variant="outline" size="sm" onClick={onOpen}>
          {t(need.kind === "unpaid" ? "cal.need.record" : need.kind === "unclosed" ? "cal.need.close" : "cal.need.decide")}
        </Button>
      )}
    </div>
  );
}

/** "Call Marc": the worker's own phone, from their record; nothing while it is read or when they have none. */
function CallWorker({ worker, name }: { worker: number; name: string }) {
  const t = useT();
  const w = useResource(api(), "/workers/{id}", { params: { path: { id: worker } } });
  const tel = dialable(w.status === "ok" ? w.data.phone : null);
  if (tel === null) return null;
  return (
    <Button asChild variant="outline" size="sm">
      <a href={`tel:${tel}`}>
        <Phone aria-hidden />
        {t("cal.need.callWorker", { name })}
      </a>
    </Button>
  );
}

/** A lead waiting for a slot: dragged onto a lane, or clicked for the starts that fit it. */
export function WaitingCard({ lead, calendar, now, late, dragged, onDrag, onPick }: { lead: Lead; calendar: Calendar; now: number; late: boolean; dragged: boolean; onDrag: ((d: Dragged | null) => void) | null; onPick: () => void }) {
  const c = contactOf(lead.pii);
  const wish = useWish(lead.booking, calendar.time_zone);
  return (
    <button
      type="button"
      draggable={onDrag !== null ? true : undefined}
      onDragStart={(e) => {
        e.dataTransfer.setData("text/plain", `${lead.brand}/${lead.lead_id}`);
        e.dataTransfer.effectAllowed = "move";
        onDrag?.({ kind: "lead", lead });
      }}
      onDragEnd={() => onDrag?.(null)}
      onClick={onPick}
      className={cn(
        "flex w-full gap-1.5 rounded-md border bg-card px-2 py-2.5 text-left hover:bg-hover",
        late ? "border-tint-warn-edge" : "border-border",
        dragged && "border-dashed opacity-40",
        onDrag !== null && "cursor-grab",
      )}
    >
      <GripVertical aria-hidden className="mt-0.5 size-3.5 flex-none text-ink-faint" />
      <span className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="flex items-baseline justify-between gap-2">
          <span className="truncate text-sm font-medium text-ink">{c.name ?? c.phone ?? lead.lead_id}</span>
          {lead.created_at !== null && <span className={cn("flex-none font-mono text-caption", late ? "text-accent-warn" : "text-ink-soft")}>{waitText(now - Date.parse(lead.created_at))}</span>}
        </span>
        <span className="truncate text-xs text-ink-mid">{[c.need, lead.postal_code].filter(Boolean).join(" · ") || "—"}</span>
        <span className="flex items-center gap-1 truncate text-xs">
          <Clock aria-hidden className="size-3 flex-none text-accent-info-ink" />
          <span className="text-accent-info-ink">{wish}</span>
          {lead.location && <span className="truncate text-ink-soft">· {lead.location}</span>}
        </span>
      </span>
    </button>
  );
}

/** A slot held for its deposit, its hold counting down. */
export function HeldCard({ appt, calendar, onDrag, onOpen }: { appt: Appointment; calendar: Calendar; onDrag: ((d: Dragged | null) => void) | null; onOpen: () => void }) {
  const t = useT();
  const locale = useLocale();
  const b = appt.booking;
  const c = contactOf(appt.pii);
  const worker = calendar.workers.find((w) => w.worker_id === b.worker_id)?.name.split(" ")[0];
  const prepay = calendar.settings.prepay;
  return (
    <button
      type="button"
      draggable={onDrag !== null ? true : undefined}
      onDragStart={(e) => {
        e.dataTransfer.setData("text/plain", `${appt.brand}/${appt.lead_id}`);
        onDrag?.({ kind: "appt", appt });
      }}
      onDragEnd={() => onDrag?.(null)}
      onClick={onOpen}
      className="flex w-full gap-1.5 rounded-md border border-dashed border-chart-6/60 bg-chart-6/5 px-2 py-2.5 text-left hover:bg-hover"
    >
      <GripVertical aria-hidden className="mt-0.5 size-3.5 flex-none text-ink-faint" />
      <span className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="flex items-center justify-between gap-2">
          <span className="truncate text-sm font-medium text-ink">{c.name ?? c.phone ?? appt.lead_id}</span>
          {b.hold_until !== null && <Countdown until={b.hold_until} />}
        </span>
        <span className="truncate text-xs text-ink-mid">{[c.need, appt.postal_code].filter(Boolean).join(" · ") || "—"}</span>
        <span className="flex items-center gap-1 truncate text-xs text-chart-6">
          <Hourglass aria-hidden className="size-3 flex-none" />
          {[b.start_at && hhmm(wallOf(b.start_at, calendar.time_zone).minutes), worker, prepay && t("cal.held.link", { amount: formatMoney(prepay.amount_cents, prepay.currency, locale) })].filter(Boolean).join(" · ")}
        </span>
      </span>
    </button>
  );
}
