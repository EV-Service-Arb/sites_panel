import { useEffect, useState } from "react";

import { api } from "@/shared/api";
import type { Currency } from "@/shared/api/schema";
import { currencyOf } from "@/shared/config/money";
import { useT } from "@/shared/i18n";
import { notifyFailure } from "@/shared/ui/notify";

/** What a brand says its money is in: its pricing's currency, else the one its calendars route in; null when nothing says one, or its calendars disagree. */
export const brandCurrencyOf = (pricing: Currency | null, calendars: readonly Currency[]): Currency | null =>
  pricing ?? (new Set(calendars).size === 1 ? (calendars[0] ?? null) : null);

/** {@link brandCurrencyOf} as the panel has it; undefined while unread. */
export function useBrandCurrency(brand: string): Currency | null | undefined {
  const t = useT();
  const [said, setSaid] = useState<{ brand: string; currency: Currency | null } | null>(null);
  useEffect(() => {
    let current = true;
    void Promise.all([api().GET("/pricing/{brand}", { params: { path: { brand } } }), api().GET("/calendars")]).then(([pricing, calendars]) => {
      if (!current) return;
      if (pricing.error) return notifyFailure(pricing.error, t);
      if (calendars.error) return notifyFailure(calendars.error, t);
      const routed = calendars.data.calendars.filter((c) => c.brand === brand).map((c) => currencyOf(c.settings.routing.currency));
      setSaid({ brand, currency: brandCurrencyOf(pricing.data.model === null ? null : currencyOf(pricing.data.model.currency), routed) });
    });
    return () => {
      current = false;
    };
  }, [brand, t]);
  return said !== null && said.brand === brand ? said.currency : undefined;
}
