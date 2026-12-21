import { Button } from "@evinvest/uikit";
import { Car, MessageSquare } from "lucide-react";
import { useState } from "react";

import { useT } from "@/shared/i18n";
import { notifyFailure } from "@/shared/ui/notify";
import { PanelOverlay } from "@/shared/ui/panel-overlay";

import { type Language, etaSms, untextable } from "../model/customer-text";
import { tellEta } from "../model/eta";
import { type Slotted, clock, customerOf, firstName } from "../model/job";
import { useTextLanguage } from "./language-pick";

const MINUTES = [10, 15, 20, 30, 45, 60, 90] as const;

/** "On my way": how long until there, picked from a sheet, never assumed. */
export function OnMyWay({ job, worker, onDone }: { job: Slotted; worker: string; onDone: () => void }) {
  const t = useT();
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const { language, ask, blocked } = useTextLanguage(job);
  const who = firstName(customerOf(job).name) ?? t("jobs.review.customer");
  const pick = async (minutes: number) => {
    setBusy(true);
    const failed = await tellEta(job, worker, minutes, language);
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
      {untextable(job) === null && <p className="text-xs text-ink-soft">{t("jobs.onMyWay.hint", { name: who })}</p>}
      <PanelOverlay open={open} onOpenChange={setOpen} title={t("jobs.eta.ask")} desktop="dialog">
        <div className="flex flex-col gap-3">
          {ask}
          <div className="grid grid-cols-4 gap-2">
            {MINUTES.map((n) => (
              <Button key={n} variant="outline" size="touch" disabled={busy || blocked} onClick={() => void pick(n)}>
                {t("time.min", { n })}
              </Button>
            ))}
          </div>
        </div>
      </PanelOverlay>
    </div>
  );
}

/** "ETA 10:24", when it was said, and the text again, in `language` (null: not texted). */
export function EtaCard({ job, worker, language }: { job: Slotted; worker: string; language: Language | null }) {
  const t = useT();
  const p = job.booking.progress;
  if (p === null || p.eta_at === null) throw new Error(`${job.lead_id}: on the way without an ETA`);
  return (
    <section className="flex flex-col gap-1 rounded-xl border border-tint-info-edge bg-tint-info-wash p-4">
      <p className="flex items-center gap-2 text-2xl font-semibold text-accent-info-ink">
        <Car aria-hidden className="size-6" />
        {t("jobs.eta", { time: clock(job, p.eta_at) })}
      </p>
      <p className="flex items-center justify-between gap-2 text-sm text-ink-soft">
        {t("jobs.eta.said", { time: clock(job, p.at) })}
        {language !== null && (
          <Button asChild variant="ghost" size="sm">
            <a href={etaSms(job, worker, p.eta_at, language)}>
              <MessageSquare aria-hidden />
              {t("jobs.eta.textAgain")}
            </a>
          </Button>
        )}
      </p>
    </section>
  );
}
