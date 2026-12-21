import { Button, Field, FieldError, FieldLabel, Input, toast } from "@evinvest/uikit";
import { useId, useState } from "react";

import { type Lead, refOf } from "@/entities/lead";
import { useBrandCurrency } from "@/entities/pricing";
import { api } from "@/shared/api";
import type { Currency } from "@/shared/api/schema";
import { useT } from "@/shared/i18n";
import { SaidCurrencyField } from "@/shared/ui/currency-field";
import { notifyFailure } from "@/shared/ui/notify";
import { useButtonSize, useControlSize } from "@/shared/ui/touch";

import { paymentFrom } from "../model/payment";

/** "Payment": the bill, our commission and the currency, in one form (entered by hand in phase 1). */
export function PaymentForm({ lead, onSaved }: { lead: Lead; onSaved: () => void }) {
  const t = useT();
  const button = useButtonSize();
  const id = useId();
  const [billed, setBilled] = useState("");
  const [commission, setCommission] = useState("");
  const said = useBrandCurrency(refOf(lead).brand);
  const [picked, setPicked] = useState<Currency | null>(null);
  const currency = said === undefined ? null : (said ?? picked);
  const [busy, setBusy] = useState(false);
  const size = useControlSize();
  const payment = paymentFrom(billed, commission, currency);
  const touched = billed !== "" && commission !== "";

  const submit = async () => {
    if (!payment) return;
    setBusy(true);
    const { error } = await api().POST("/leads/{brand}/{lead}/payments", { params: { path: refOf(lead) }, body: payment });
    setBusy(false);
    if (error !== undefined) return notifyFailure(error, t);
    toast.positive(t("payment.saved"));
    setBilled("");
    setCommission("");
    onSaved();
  };

  return (
    <form
      className="flex flex-col gap-3"
      onSubmit={(e) => {
        e.preventDefault();
        void submit();
      }}
    >
      {/* Two amounts side by side and the currency under them on a phone: three columns of 360px squeeze the labels onto two lines and the inputs out of line. */}
      <div className="grid grid-cols-2 items-end gap-2 md:grid-cols-(--grid-payment)">
        <Field className="flex flex-col gap-1">
          <FieldLabel htmlFor={`${id}-billed`}>{t("payment.billed")}</FieldLabel>
          <Input id={`${id}-billed`} size={size} inputMode="decimal" aria-invalid={touched && !payment} value={billed} onChange={(e) => setBilled(e.target.value)} />
        </Field>
        <Field className="flex flex-col gap-1">
          <FieldLabel htmlFor={`${id}-commission`}>{t("payment.commission")}</FieldLabel>
          <Input id={`${id}-commission`} size={size} inputMode="decimal" aria-invalid={touched && !payment} value={commission} onChange={(e) => setCommission(e.target.value)} />
        </Field>
        <SaidCurrencyField className="col-span-2 md:col-span-1" label={t("payment.currency")} said={said} value={picked} onChange={setPicked} />
      </div>
      {touched && !payment && <FieldError>{t("payment.invalid")}</FieldError>}
      <Button type="submit" size={button()} className="self-start" disabled={busy || !payment}>
        {t("payment.submit")}
      </Button>
    </form>
  );
}
