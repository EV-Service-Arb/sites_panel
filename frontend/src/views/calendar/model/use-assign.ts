import { toast } from "@evinvest/uikit";

import type { LeadRef } from "@/entities/lead";
import { api } from "@/shared/api";
import type { BookingAssign } from "@/shared/api/schema";
import { useT } from "@/shared/i18n";
import { useKeyedWrite } from "@/shared/lib/use-keyed-write";
import { notifyFailure } from "@/shared/ui/notify";

/** A slot given to a worker, or moved (`booking.assigned`): told as a toast, the board read again either way. `assign` resolves true once written. */
export function useAssign(onChanged: () => void) {
  const t = useT();
  const { busy, run, forget } = useKeyedWrite();
  const assign = async (ref: LeadRef, body: BookingAssign): Promise<boolean> => {
    const outcome = await run({ ref, body }, (key) => api().POST("/leads/{brand}/{lead}/booking/assign", { params: { path: ref, header: { "Idempotency-Key": key } }, body }));
    onChanged();
    if (outcome.ok) {
      toast.positive(t("cal.assigned"));
      return true;
    }
    forget();
    notifyFailure(outcome.failure, t);
    return false;
  };
  return { busy, assign };
}
