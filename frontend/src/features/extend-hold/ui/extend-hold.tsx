import { Button, Popover, PopoverContent, PopoverTrigger, toast } from "@evinvest/uikit";
import { TimerReset } from "lucide-react";
import { useState } from "react";

import { api } from "@/shared/api";
import { useT } from "@/shared/i18n";
import { notifyFailure } from "@/shared/ui/notify";

/** What the panel takes: past the hold, before the start, at most 23 h from now. */
const AHEAD_MAX_MS = 23 * 3_600_000;
const STEPS_MIN = [15, 30, 60, 180] as const;

/** "Hold longer": a held slot's hold moved later, by a step that keeps it before the start. */
export function ExtendHold({ brand, lead, holdUntil, startAt, now, onMoved }: { brand: string; lead: string; holdUntil: string; startAt: string; now: number; onMoved: () => void }) {
  const t = useT();
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const hold = Date.parse(holdUntil);
  const latest = Math.min(Date.parse(startAt) - 60_000, now + AHEAD_MAX_MS);
  const steps = STEPS_MIN.filter((m) => hold + m * 60_000 <= latest);
  if (steps.length === 0) return null;
  const move = async (minutes: number) => {
    setBusy(true);
    const { error } = await api().POST("/leads/{brand}/{lead}/booking/hold", {
      params: { path: { brand, lead } },
      body: { hold_until: new Date(hold + minutes * 60_000).toISOString() },
    });
    setBusy(false);
    setOpen(false);
    if (error) return notifyFailure(error, t);
    toast.positive(t("hold.moved"));
    onMoved();
  };
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>
        <Button variant="ghost" size="sm" disabled={busy}>
          <TimerReset aria-hidden />
          {t("hold.longer")}
        </Button>
      </PopoverTrigger>
      <PopoverContent align="start" className="flex w-40 flex-col gap-1 p-2">
        {steps.map((m) => (
          <Button key={m} variant="ghost" size="sm" disabled={busy} onClick={() => void move(m)}>
            {t("hold.by", { minutes: m })}
          </Button>
        ))}
      </PopoverContent>
    </Popover>
  );
}
