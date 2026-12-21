import { Button, Popover, PopoverContent, PopoverTrigger, cn } from "@evinvest/uikit";
import { ArrowRightLeft } from "lucide-react";
import { useState } from "react";

import { type Appointment, type Calendar, wallOf } from "@/entities/calendar";
import { useT } from "@/shared/i18n";

import { type Target, type Verdict, verdictOf } from "../model/rules";
import { WorkerAvatar } from "./parts";

/** The same start with another worker, each judged as a drop on their lane would be. */
export function Reassign({ calendar, appointments, appt, now, onPick }: { calendar: Calendar; appointments: readonly Appointment[]; appt: Appointment; now: number; onPick: (at: Target, v: Verdict) => void }) {
  const t = useT();
  const [open, setOpen] = useState(false);
  const b = appt.booking;
  if (b.start_at === null) throw new Error(`${appt.lead_id}: a slot to reassign has a start`);
  const at = wallOf(b.start_at, calendar.time_zone);
  const others = calendar.workers.filter((w) => w.active && w.worker_id !== b.worker_id);
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>
        <Button variant="outline" size="sm">
          <ArrowRightLeft aria-hidden />
          {t("cal.sheet.reassign")}
        </Button>
      </PopoverTrigger>
      <PopoverContent align="start" className="flex w-72 flex-col gap-1 p-2">
        {others.length === 0 && <p className="p-2 text-sm text-ink-soft">{t("cal.free.noOther")}</p>}
        {others.map((w) => {
          const target = { worker: w.worker_id, date: at.date, minutes: at.minutes };
          const v = verdictOf(calendar, appointments, appt, target, now);
          return (
            <button
              key={w.worker_id}
              type="button"
              disabled={v.kind === "busy" || v.kind === "skipped"}
              onClick={() => {
                setOpen(false);
                onPick(target, v);
              }}
              className="flex items-center gap-2 rounded-md p-2 text-left text-sm hover:bg-hover disabled:opacity-50"
            >
              <WorkerAvatar calendar={calendar} worker={w.worker_id} />
              <span className="flex-1 text-ink">{w.name}</span>
              <span className={cn("text-xs", v.kind === "fits" ? "text-positive-ink" : v.kind === "ask" ? "text-accent-warn" : "text-accent-error")}>
                {v.kind === "fits" ? t("cal.ghost.fits") : v.kind === "ask" ? t(`cal.ghost.${v.asks[0]?.kind ?? "hours"}`) : t("cal.sheet.busy")}
              </span>
            </button>
          );
        })}
      </PopoverContent>
    </Popover>
  );
}
