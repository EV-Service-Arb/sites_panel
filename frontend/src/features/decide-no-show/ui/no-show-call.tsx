import { Button, toast } from "@evinvest/uikit";
import { CalendarClock, Euro, Undo2 } from "lucide-react";
import { useState } from "react";

import { type Attempt, api, attemptFor } from "@/shared/api";
import { useLocale, useT } from "@/shared/i18n";
import { formatMoney } from "@/shared/lib/format";
import { notifyFailure } from "@/shared/ui/notify";

/**
 * A no-show waiting for the operator's call (Figma J8): what the worker reported, then rebook, keep or
 * refund the deposit. Keep and refund are one decision, sent once (a retry replays it).
 */
export function NoShowCall({
  brand,
  lead,
  told,
  deposit,
  onRebook,
  onDecided,
}: {
  brand: string;
  lead: string;
  /** The worker's report, said in a line. */
  told: string;
  deposit: { cents: number; currency: string } | null;
  /** Null: no slot to move it to from here. */
  onRebook: (() => void) | null;
  onDecided: () => void;
}) {
  const t = useT();
  const locale = useLocale();
  const [busy, setBusy] = useState(false);
  const [attempt, setAttempt] = useState<Attempt | null>(null);
  const decide = async (decision: "close" | "refund") => {
    const body = { decision };
    const a = attemptFor(attempt, body);
    setAttempt(a);
    setBusy(true);
    const { error } = await api().POST("/leads/{brand}/{lead}/booking/no_show", {
      params: { path: { brand, lead }, header: { "Idempotency-Key": a.key } },
      body,
    });
    setBusy(false);
    if (error) return notifyFailure(error, t);
    toast.positive(t(`noShow.saved.${decision}`));
    onDecided();
  };
  return (
    <section className="flex flex-col gap-2 rounded-lg border border-accent-error/60 p-3 text-sm">
      <p className="text-ink">{told}</p>
      <div className="flex flex-wrap gap-2">
        {onRebook !== null && (
          <Button size="sm" disabled={busy} onClick={onRebook}>
            <CalendarClock aria-hidden />
            {t("noShow.rebook")}
          </Button>
        )}
        {deposit !== null && (
          <>
            <Button variant="outline" size="sm" disabled={busy} onClick={() => void decide("close")}>
              <Euro aria-hidden />
              {t("noShow.keep")}
            </Button>
            <Button variant="outline" size="sm" disabled={busy} onClick={() => void decide("refund")}>
              <Undo2 aria-hidden />
              {t("noShow.refund", { amount: formatMoney(deposit.cents, deposit.currency, locale) })}
            </Button>
          </>
        )}
      </div>
    </section>
  );
}
