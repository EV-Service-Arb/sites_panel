import { useState } from "react";

import type { Calendar, CalendarWorker } from "@/entities/calendar";
import { api } from "@/shared/api";
import { useT } from "@/shared/i18n";
import { notifyFailure } from "@/shared/ui/notify";

type Patch = Partial<Pick<CalendarWorker, "active" | "priority_bp">>;

/** A member's routing changed, the rest of their membership as it stands. Whether it saved. */
export function useSaveMember(calendar: Calendar, onSaved: () => void) {
  const t = useT();
  const [busy, setBusy] = useState(false);
  const save = async (w: CalendarWorker, patch: Patch): Promise<boolean> => {
    setBusy(true);
    const { error } = await api().PUT("/calendars/{id}/workers/{worker}", {
      params: { path: { id: calendar.id, worker: w.worker_id } },
      body: { hours: w.hours, time_off: w.time_off, active: w.active, coverage: w.coverage, priority_bp: w.priority_bp, ...patch, expected_updated_at: w.updated_at },
    });
    setBusy(false);
    if (error) notifyFailure(error, t);
    else onSaved();
    return error === undefined;
  };
  return { busy, save };
}
