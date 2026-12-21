import { Field, FieldLabel, Select, SelectContent, SelectItem, SelectTrigger, SelectValue, cn } from "@evinvest/uikit";
import { useId } from "react";

import { type Currency, currencyValues } from "@/shared/api/schema";
import { useT } from "@/shared/i18n";

import { useControlSize } from "./touch";

/** The currency beside an amount: one of the currencies the panel bills in; `null` while none is chosen. */
export function CurrencyField({ label, value, onChange, className }: { label: string; value: Currency | null; onChange: (currency: Currency) => void; className?: string }) {
  const id = useId();
  const size = useControlSize();
  const pick = (v: string) => {
    const currency = currencyValues.find((c) => c === v);
    if (currency === undefined) throw new Error(`${v} is none of the currencies offered`);
    onChange(currency);
  };
  return (
    <Field className={cn("flex flex-col gap-1", className)}>
      <FieldLabel htmlFor={id}>{label}</FieldLabel>
      <Select value={value ?? ""} onValueChange={pick}>
        <SelectTrigger id={id} size={size} className="w-full">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          {currencyValues.map((c) => (
            <SelectItem key={c} value={c}>
              {c}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
    </Field>
  );
}

/** A currency already said (by the brand, the calendar) shown as such; asked only while nothing says one. `said` undefined: not read yet. */
export function SaidCurrencyField({ label, said, value, onChange, className }: { label: string; said: Currency | null | undefined; value: Currency | null; onChange: (currency: Currency) => void; className?: string }) {
  const t = useT();
  if (said === null)
    return (
      <div className={cn("flex flex-col gap-1", className)}>
        <CurrencyField label={label} value={value} onChange={onChange} />
        <span className="text-xs text-ink-soft">{t("money.currency.required")}</span>
      </div>
    );
  return (
    <div className={cn("flex flex-col gap-1", className)}>
      <span className="text-sm text-ink">{label}</span>
      <output className="font-mono text-sm text-ink">{said ?? "—"}</output>
      {said !== undefined && <span className="text-xs text-ink-soft">{t("money.currency.said")}</span>}
    </div>
  );
}
