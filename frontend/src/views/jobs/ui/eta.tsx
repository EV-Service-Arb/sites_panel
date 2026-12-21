import { Button } from "@evinvest/uikit";
import { Car, MessageSquare } from "lucide-react";
import { useState } from "react";

import { dialable } from "@/entities/lead";
import { useT } from "@/shared/i18n";
import { notifyFailure } from "@/shared/ui/notify";
import { PanelOverlay } from "@/shared/ui/panel-overlay";

import { etaSms, tellEta } from "../model/eta";
import { type Slotted, clock, customerOf, firstName } from "../model/job";

const MINUTES = [10, 15, 20, 30, 45, 60, 90] as const;

/** "On my way": how long until there, picked from a sheet, never assumed. */
export function OnMyWay({ job, worker, onDone }: { job: Slotted; worker: string; onDone: () => void }) {
  const t = useT();
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const who = firstName(customerOf(job).name) ?? t("jobs.review.customer");
  const pick = async (minutes: number) => {
    setBusy(true);
    const failed = await tellEta(job, worker, minutes, t);
    setBusy(false);
    if (failed !== null) return notifyFailure(failed, t);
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
