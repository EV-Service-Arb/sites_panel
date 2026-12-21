import { JOB_LIMITS, PRICING_CURRENCY } from "@evinvest/sites-contract";
import { Button, Field, FieldLabel, InputGroup, InputGroupAddon, InputGroupInput, InputGroupText, Textarea, ToggleGroup, ToggleGroupItem, toast } from "@evinvest/uikit";
import { CircleCheck } from "lucide-react";
import { useId, useState } from "react";

import { api } from "@/shared/api";
import { type JobPaymentMethod as PaymentMethod, jobPaymentMethodValues as paymentMethodValues } from "@/shared/api/schema";
import { type T, useT } from "@/shared/i18n";
import { parseMoney } from "@/shared/lib/format";
import { notifyFailure } from "@/shared/ui/notify";
import { ScreenFrame } from "@/shared/ui/screen-frame";

import { type Slotted, customerOf, depositOf, firstName, totalOf } from "../model/job";
import { BackRow, SectionTitle, Stepper, useMoney } from "./parts";
import { Photos } from "./photos";

export interface Collected {
  amount: string;
  method: PaymentMethod | null;
}

/** The payment the form says; `null` for none (nothing typed), `undefined` while it says one only partly. */
function paymentOf(c: Collected): { amount: number; method: PaymentMethod } | null | undefined {
  if (c.amount.trim() === "") return null;
  const amount = parseMoney(c.amount);
  return amount === null || amount === 0 || c.method === null ? undefined : { amount, method: c.method };
}

async function pay(job: Slotted, p: { amount: number; method: PaymentMethod }, t: T): Promise<boolean> {
  const { error } = await api().POST("/jobs/{brand}/{lead}/payment", {
    params: { path: { brand: job.brand, lead: job.lead_id } },
    body: { amount: p.amount, currency: PRICING_CURRENCY, method: p.method },
  });
  if (error) notifyFailure(error, t);
  return !error;
}

/** What the customer paid on site and how; with the deposit beside it. */
function CollectFields({ job, value, onChange }: { job: Slotted; value: Collected; onChange: (c: Collected) => void }) {
  const t = useT();
  const id = useId();
  const money = useMoney();
  const deposit = depositOf(job);
  const typed = parseMoney(value.amount);
  const total = deposit !== null && typed !== null ? totalOf([deposit, { cents: typed, currency: PRICING_CURRENCY }]) : null;
  return (
    <div className="flex flex-col gap-3">
      <Field className="flex flex-col gap-1">
        <FieldLabel htmlFor={id}>
          <SectionTitle>{t("jobs.collected")}</SectionTitle>
        </FieldLabel>
        <InputGroup className="h-16">
          <InputGroupAddon>
            <InputGroupText className="text-2xl">{PRICING_CURRENCY}</InputGroupText>
          </InputGroupAddon>
          <InputGroupInput
            id={id}
            inputMode="decimal"
            className="font-mono text-3xl"
            aria-invalid={value.amount !== "" && (typed === null || typed === 0)}
            value={value.amount}
            onChange={(e) => onChange({ ...value, amount: e.target.value })}
          />
          {deposit && total && (
            <InputGroupAddon align="inline-end">
              <InputGroupText>{t("jobs.collected.withDeposit", { deposit: money(deposit), total: money(total) })}</InputGroupText>
            </InputGroupAddon>
          )}
        </InputGroup>
      </Field>
      <ToggleGroup
        type="single"
        variant="outline"
        size="lg"
        aria-label={t("jobs.method")}
        className="self-start"
        value={value.method ?? ""}
        onValueChange={(v) => onChange({ ...value, method: paymentMethodValues.find((m) => m === v) ?? null })}
      >
        {paymentMethodValues.map((m) => (
          <ToggleGroupItem key={m} value={m}>
            {t(`jobs.method.${m}`)}
          </ToggleGroupItem>
        ))}
      </ToggleGroup>
    </div>
  );
}

const paidLabel = (t: T, money: string, method: PaymentMethod) => t("jobs.paidBy", { amount: money, method: t(`payment.method.${method}`) });

/** A done job's payment, when the worker's share is agreed: else the operator records it. */
export function CollectForm({ job, onPaid }: { job: Slotted; onPaid: () => void }) {
  const t = useT();
  const money = useMoney();
  const [c, setC] = useState<Collected>({ amount: "", method: null });
  const [busy, setBusy] = useState(false);
  if (job.commission_bp === null) return <p className="text-sm text-ink-soft">{t("jobs.operatorRecords", { name: firstName(customerOf(job).name) ?? t("jobs.review.customer") })}</p>;
  const p = paymentOf(c);
  return (
    <div className="flex flex-col gap-3">
      <CollectFields job={job} value={c} onChange={setC} />
      <Button
        size="touch"
        disabled={busy || !p}
        onClick={async () => {
          if (!p) return;
          setBusy(true);
          const ok = await pay(job, p, t);
          setBusy(false);
          if (ok) onPaid();
        }}
      >
        <CircleCheck aria-hidden />
        {p ? paidLabel(t, money({ cents: p.amount, currency: PRICING_CURRENCY }), p.method) : t("jobs.record")}
      </Button>
    </div>
  );
}

/** J4: the work's photos, what was paid, a note; done, then the payment. */
export function FinishScreen({ job, onBack, onPhotos, onClosed }: { job: Slotted; onBack: () => void; onPhotos: () => void; onClosed: () => void }) {
  const t = useT();
  const money = useMoney();
  const c = customerOf(job);
  const [collected, setCollected] = useState<Collected>({ amount: "", method: null });
  const [note, setNote] = useState("");
  const [busy, setBusy] = useState(false);
  const worked = job.photos.some((p) => p.role === "work");
  const payment = job.commission_bp === null ? null : paymentOf(collected);

  const finish = async () => {
    if (payment === undefined) return;
    setBusy(true);
    const { error } = await api().POST("/jobs/{brand}/{lead}/status", {
      params: { path: { brand: job.brand, lead: job.lead_id } },
      body: { status: "done", note: note.trim() === "" ? null : note.trim() },
    });
    if (error) {
      setBusy(false);
      return notifyFailure(error, t);
    }
    const paid = payment === null || (await pay(job, payment, t));
    setBusy(false);
    toast.positive(t(paid && payment !== null ? "jobs.saved.paid" : "booking.saved.done"));
    onClosed();
  };

  return (
    <ScreenFrame title={t("jobs.finish.title")}>
      <div className="mx-auto flex w-full max-w-md flex-col gap-4">
        <BackRow label={c.name ?? c.phone ?? job.lead_id} onBack={onBack} />
        <Stepper at={2} />
        <SectionTitle end={t("jobs.required")}>{t("jobs.photos.work")}</SectionTitle>
        <Photos job={job} roles={["work"]} add="work" onAdded={onPhotos} />
        {job.commission_bp === null ? (
          <p className="text-sm text-ink-soft">{t("jobs.operatorRecords", { name: firstName(c.name) ?? t("jobs.review.customer") })}</p>
        ) : (
          <CollectFields job={job} value={collected} onChange={setCollected} />
        )}
        <Textarea aria-label={t("jobs.note")} placeholder={t("jobs.note.work")} maxLength={JOB_LIMITS.noteMaxChars} value={note} onChange={(e) => setNote(e.target.value)} />
        <Button size="touch" disabled={busy || !worked || payment === undefined} onClick={() => void finish()}>
          <CircleCheck aria-hidden />
          {payment ? `${t("jobs.done")} · ${paidLabel(t, money({ cents: payment.amount, currency: PRICING_CURRENCY }), payment.method)}` : t(job.commission_bp === null ? "jobs.done" : "jobs.done.unpaid")}
        </Button>
        {!worked && <p className="text-center text-xs text-ink-soft">{t("jobs.photos.work.why")}</p>}
      </div>
    </ScreenFrame>
  );
}
