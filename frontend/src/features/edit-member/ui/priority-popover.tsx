import { useResource } from "@evinvest/api/react";
import { Button, Popover, PopoverContent, PopoverTrigger, toast } from "@evinvest/uikit";
import { Minus, Plus } from "lucide-react";
import { type ReactNode, useState } from "react";

import { type Calendar, type CalendarWorker, dayTitle, hhmm, wallOf, workerColor } from "@/entities/calendar";
import { cents, pct } from "@/entities/routing";
import { api } from "@/shared/api";
import type { RoutingCandidate } from "@/shared/api/schema";
import { useLocale, useT } from "@/shared/i18n";
import { formatCents } from "@/shared/lib/format";

import { useSaveMember } from "../model/use-save-member";

const STEP = 500;
const MAX = 100_000;

export interface PriorityRequest {
  start_at: string;
  postal_code: string | null;
}

/** "×0.80": a member's priority, stepped, with what it would change before it is saved (Figma 10:306). */
export function PriorityPopover({ calendar, member, request, currency, children, onSaved }: { calendar: Calendar; member: CalendarWorker; request: PriorityRequest | null; currency: string; children: ReactNode; onSaved: () => void }) {
  const t = useT();
  const [open, setOpen] = useState(false);
  const [bp, setBp] = useState(member.priority_bp);
  const { busy, save } = useSaveMember(calendar, () => {
    toast.positive(t("routing.prio.saved"));
    setOpen(false);
    onSaved();
  });
  const x = (bp / 10_000).toFixed(2);
  return (
    <Popover
      open={open}
      onOpenChange={(o) => {
        setOpen(o);
        if (o) setBp(member.priority_bp);
      }}
    >
      <PopoverTrigger asChild>{children}</PopoverTrigger>
      <PopoverContent align="start" className="flex w-80 flex-col gap-3 p-4">
        <div className="flex items-center justify-between">
          <span className="flex items-center gap-2 font-medium text-ink">
            <span aria-hidden className="size-2 rounded-full" style={{ background: workerColor(calendar.workers, member.worker_id) }} />
            {member.name}
          </span>
          <span className="text-sm text-ink-soft">{t("routing.prio.title")}</span>
        </div>
        <div className="flex items-center gap-3">
          <Button variant="outline" size="sm" icon aria-label={t("routing.prio.less")} disabled={bp === 0} onClick={() => setBp(Math.max(0, bp - STEP))}>
            <Minus aria-hidden />
          </Button>
          <span className="rounded-md border border-accent-info-ink px-4 py-1.5 font-mono text-xl text-accent-info-ink">×{x}</span>
          <Button variant="outline" size="sm" icon aria-label={t("routing.prio.more")} disabled={bp >= MAX} onClick={() => setBp(Math.min(MAX, bp + STEP))}>
            <Plus aria-hidden />
          </Button>
          <span className="ml-auto font-mono text-xs text-ink-faint">{t("routing.prio.bp", { bp })}</span>
        </div>
        {open && bp !== member.priority_bp && <IfSaved calendar={calendar} worker={member.worker_id} bp={bp} request={request} currency={currency} />}
        <div className="flex justify-end gap-2">
          <Button variant="ghost" size="sm" onClick={() => setOpen(false)}>
            {t("routing.prio.cancel")}
          </Button>
          <Button size="sm" disabled={busy || bp === member.priority_bp} onClick={() => void save(member, { priority_bp: bp })}>
            {t("routing.prio.save", { x })}
          </Button>
        </div>
      </PopoverContent>
    </Popover>
  );
}

/** The next request ranked again under `bp`, and the window's implied shares as they were and would have been. */
function IfSaved({ calendar, worker, bp, request, currency }: { calendar: Calendar; worker: number; bp: number; request: PriorityRequest | null; currency: string }) {
  const t = useT();
  const locale = useLocale();
  if (request === null) return <p className="text-xs text-ink-soft">{t("routing.prio.noRequest")}</p>;
  return <IfSavedAt calendar={calendar} worker={worker} bp={bp} request={request} currency={currency} t={t} locale={locale} />;
}

function IfSavedAt({ calendar, worker, bp, request, currency, t, locale }: { calendar: Calendar; worker: number; bp: number; request: PriorityRequest; currency: string; t: ReturnType<typeof useT>; locale: string }) {
  const query = { start_at: request.start_at, worker_id: worker, priority_bp: bp, ...(request.postal_code === null ? {} : { postal_code: request.postal_code }) };
  const preview = useResource(api(), "/calendars/{id}/routing/preview", { params: { path: { id: calendar.id }, query } });
  if (preview.status !== "ok") return <p className="h-24 text-xs text-ink-faint">…</p>;
  const p = preview.data;
  const w = p.what_if;
  if (w === null) throw new Error("a preview asked a what-if answered none");
  const rankOf = (cs: RoutingCandidate[]) => cs.findIndex((c) => c.worker_id === worker);
  const before = rankOf(p.candidates);
  const after = rankOf(w.candidates);
  const total = (k: "implied_ppm" | "what_if_ppm") => w.implied.reduce((s, i) => s + i[k], 0);
  const mine = w.implied.find((i) => i.worker_id === worker);
  const share = (k: "implied_ppm" | "what_if_ppm") => (mine === undefined || total(k) === 0 ? "—" : pct((mine[k] / total(k)) * 1_000_000, locale));
  const money = (c: RoutingCandidate | undefined) => (c === undefined ? "—" : formatCents(cents(c.score_millicents), currency, locale));
  const wall = wallOf(request.start_at, calendar.time_zone);
  const out = p.excluded.find((o) => o.worker_id === worker);
  return (
    <div className="flex flex-col gap-2 text-sm">
      <span className="font-mono text-xs tracking-wide text-ink-faint uppercase">{t("routing.prio.ifSaved")}</span>
      <span className="text-xs text-ink-faint">{t("routing.prio.forRequest", { at: `${dayTitle(wall.date, locale)} ${hhmm(wall.minutes)}${request.postal_code === null ? "" : ` · ${request.postal_code}`}` })}</span>
      {before < 0 ? (
        <span className="text-xs text-ink-soft">{t("routing.prio.notCandidate", { why: out === undefined ? (p.refused ?? "—") : t(`routing.excluded.${out.why}`) })}</span>
      ) : (
        <>
          <Row label={t("routing.prio.score")} value={`${money(p.candidates[before])} → ${money(w.candidates[after])}`} />
          <Row label={t("routing.prio.rank")} value={`#${before + 1} → #${after + 1}`} />
        </>
      )}
      <Row label={t("routing.prio.share")} value={`${share("implied_ppm")} → ${share("what_if_ppm")}`} />
    </div>
  );
}

function Row({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex justify-between gap-2">
      <span className="text-ink-soft">{label}</span>
      <span className="font-mono text-ink">{value}</span>
    </div>
  );
}
