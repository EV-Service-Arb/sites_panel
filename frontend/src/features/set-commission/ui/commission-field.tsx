import { Button, Field, FieldDescription, FieldLabel, Input, toast } from "@evinvest/uikit";
import { useId, useState } from "react";

import type { CalendarWorker } from "@/entities/calendar";
import { api } from "@/shared/api";
import { useT } from "@/shared/i18n";
import { notifyFailure } from "@/shared/ui/notify";

/** "12.5" → 1250; null for what is not a share of 0–100 % in hundredths. */
function bpOf(text: string): number | null {
  if (!/^\d{1,3}([.,]\d{1,2})?$/.test(text.trim())) return null;
  const bp = Math.round(Number(text.trim().replace(",", ".")) * 100);
  return bp <= 10_000 ? bp : null;
}

/** A worker's agreed share in a calendar: our commission on what their clients pay them, said apart from their week. */
export function CommissionField({ calendar, worker }: { calendar: number; worker: CalendarWorker }) {
  const t = useT();
  const id = useId();
  const [text, setText] = useState(worker.commission_bp === null ? "" : String(worker.commission_bp / 100));
  const [busy, setBusy] = useState(false);
  const bp = bpOf(text);
  const save = async () => {
    setBusy(true);
    const { error } = await api().PUT("/calendars/{id}/workers/{worker}/commission", {
      params: { path: { id: calendar, worker: worker.worker_id } },
      body: { commission_bp: bp, expected_updated_at: worker.updated_at },
    });
    setBusy(false);
    if (error) return notifyFailure(error, t);
    toast.positive(t("commission.saved"));
  };
  return (
    <Field className="flex flex-col gap-1">
      <FieldLabel htmlFor={id}>{t("commission.label")}</FieldLabel>
      <div className="flex items-center gap-2">
        <Input id={id} inputMode="decimal" className="w-24" value={text} placeholder={t("commission.unsaid")} onChange={(e) => setText(e.target.value)} aria-invalid={bp === null} />
        <span className="text-sm text-ink-soft">%</span>
        <Button variant="outline" size="sm" disabled={busy || bp === null || bp === worker.commission_bp} onClick={() => void save()}>
          {t("cal.workers.save")}
        </Button>
      </div>
      <FieldDescription>{t("commission.hint")}</FieldDescription>
    </Field>
  );
}
