import { JOB_LIMITS } from "@evinvest/sites-contract";
import { Button } from "@evinvest/uikit";
import { Car, MessageSquare } from "lucide-react";
import { useState } from "react";

import { dialable } from "@/entities/lead";
import { api } from "@/shared/api";
import { type T, useT } from "@/shared/i18n";
import { notifyFailure } from "@/shared/ui/notify";
import { PanelOverlay } from "@/shared/ui/panel-overlay";

import { type Slotted, clock, customerOf, firstName } from "../model/job";

const MINUTES = [10, 15, 20, 30, 45, 60, 90] as const;

/** The text telling the customer when the worker will be there; null without a number to text. */
export function etaSms(job: Slotted, worker: string, etaAt: string | number, t: T): string | null {
  const tel = dialable(customerOf(job).phone);
  if (tel === null) return null;
  const name = firstName(customerOf(job).name);
  const vars = { worker: firstName(worker) ?? worker, brand: job.brand, time: clock(job, etaAt) };
  const body = name === null ? t("jobs.eta.sms.noName", vars) : t("jobs.eta.sms", { ...vars, name });
  return `sms:${tel}?body=${encodeURIComponent(body)}`;
}

/** On the way, there in `minutes` (again while on the way: a new ETA), then the customer's text opened. */
export async function tellEta(job: Slotted, worker: string, minutes: number, t: T): Promise<boolean> {
  if (minutes < 1 || minutes > JOB_LIMITS.etaMaxMinutes) throw new Error(`eta of ${minutes} min is out of 1..${JOB_LIMITS.etaMaxMinutes}`);
  const { error } = await api().POST("/jobs/{brand}/{lead}/progress", {
    params: { path: { brand: job.brand, lead: job.lead_id } },
    body: { step: "on_the_way", eta_minutes: minutes },
  });
  if (error) {
    notifyFailure(error, t);
    return false;
  }
  const sms = etaSms(job, worker, Date.now() + minutes * 60_000, t);
  if (sms !== null) window.location.assign(sms);
  return true;
}

/** "On my way": how long until there, picked from a sheet, never assumed. */
export function OnMyWay({ job, worker, onDone }: { job: Slotted; worker: string; onDone: () => void }) {
  const t = useT();
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const who = firstName(customerOf(job).name) ?? t("jobs.review.customer");
  const pick = async (minutes: number) => {
    setBusy(true);
    const ok = await tellEta(job, worker, minutes, t);
    setBusy(false);
    if (!ok) return;
    setOpen(false);
    onDone();
  };
  return (
    <div className="flex flex-col gap-1">
      <Button size="touch" onClick={() => setOpen(true)}>
        <Car aria-hidden />
        {t("jobs.onMyWay")}
      </Button>
      {dialable(customerOf(job).phone) !== null && <p className="text-xs text-ink-soft">{t("jobs.onMyWay.hint", { name: who })}</p>}
      <PanelOverlay open={open} onOpenChange={setOpen} title={t("jobs.eta.ask")} desktop="dialog">
        <div className="grid grid-cols-4 gap-2">
          {MINUTES.map((n) => (
            <Button key={n} variant="outline" size="touch" disabled={busy} onClick={() => void pick(n)}>
              {t("time.min", { n })}
            </Button>
          ))}
        </div>
      </PanelOverlay>
    </div>
  );
}

/** "ETA 10:24", when it was said, and the text again. */
export function EtaCard({ job, worker }: { job: Slotted; worker: string }) {
  const t = useT();
  const p = job.booking.progress;
  if (p === null || p.eta_at === null) throw new Error(`${job.lead_id}: on the way without an ETA`);
  const sms = etaSms(job, worker, p.eta_at, t);
  return (
    <section className="flex flex-col gap-1 rounded-xl border border-tint-info-edge bg-tint-info-wash p-4">
      <p className="flex items-center gap-2 text-2xl font-semibold text-accent-info-ink">
        <Car aria-hidden className="size-6" />
        {t("jobs.eta", { time: clock(job, p.eta_at) })}
      </p>
      <p className="flex items-center justify-between gap-2 text-sm text-ink-soft">
        {t("jobs.eta.said", { time: clock(job, p.at) })}
        {sms !== null && (
          <Button asChild variant="ghost" size="sm">
            <a href={sms}>
              <MessageSquare aria-hidden />
              {t("jobs.eta.textAgain")}
            </a>
          </Button>
        )}
      </p>
    </section>
  );
}
