import { toast } from "@evinvest/uikit";
import type { ReactNode } from "react";

import type { LeadRef } from "@/entities/lead";
import { api } from "@/shared/api";
import type { BookingAssign } from "@/shared/api/schema";
import { useT } from "@/shared/i18n";
import { useKeyedWrite } from "@/shared/lib/use-keyed-write";
import { notifyFailure } from "@/shared/ui/notify";

/**
 * The board's writes: a slot given or moved (`booking.assigned`), or taken off the board (`booking.cleared`).
 * Each is told as a toast — with an undo when one restores what was — and the board is read again either way.
 * A 409 `worker_busy` is a race the board could not see: someone else's write landed first.
 */
export function useBoardWrites(onChanged: () => void) {
  const t = useT();
  const { busy, run, forget } = useKeyedWrite();
  const told = (said: ReactNode, undo: (() => void) | null) => {
    const id = toast.positive(
      <span className="flex items-center gap-3">
        <span>{said}</span>
        {undo !== null && (
          <button
            type="button"
            className="font-medium text-primary-ink underline-offset-2 hover:underline"
            onClick={() => {
              toast.dismiss(id);
              undo();
            }}
          >
            {t("cal.undo")}
          </button>
        )}
      </span>,
      { duration: undo === null ? 4000 : 8000 },
    );
  };
  const refused = (failure: Parameters<typeof notifyFailure>[0]) => {
    forget();
    if (failure.code === "worker_busy") toast.error(t("cal.race"));
    else notifyFailure(failure, t);
  };
  const assign = async (ref: LeadRef, body: BookingAssign, said: ReactNode, undo: (() => void) | null): Promise<boolean> => {
    const outcome = await run({ ref, body }, (key) => api().POST("/leads/{brand}/{lead}/booking/assign", { params: { path: ref, header: { "Idempotency-Key": key } }, body }));
    onChanged();
    if (!outcome.ok) {
      refused(outcome.failure);
      return false;
    }
    told(said, undo);
    return true;
  };
  const clear = async (ref: LeadRef, said: ReactNode, undo: () => void): Promise<boolean> => {
    const outcome = await run({ ref, clear: true }, (key) => api().POST("/leads/{brand}/{lead}/booking", { params: { path: ref, header: { "Idempotency-Key": key } }, body: { action: "clear" } }));
    onChanged();
    if (!outcome.ok) {
      refused(outcome.failure);
      return false;
    }
    told(said, undo);
    return true;
  };
  return { busy, assign, clear };
}
