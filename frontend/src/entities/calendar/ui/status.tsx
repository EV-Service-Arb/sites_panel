import type { BookingStatus } from "@evinvest/sites-contract";
import { cn } from "@evinvest/uikit";

import { useT } from "@/shared/i18n";

/** A block's fill and edge by where its booking stands (Figma 18a's legend). */
export const STATUS_CLASS: Record<BookingStatus, string> = {
  none: "border-border bg-card",
  requested: "border-dashed border-border bg-card",
  booked: "border-border-strong bg-tint-neutral-fill",
  held: "border-dashed border-chart-6 bg-chart-6/10",
  done: "border-tint-positive-edge bg-tint-positive-wash",
  no_show: "border-tint-error-edge bg-tint-error-wash",
  canceled: "border-dashed border-border bg-transparent text-ink-soft line-through",
};

const SHOWN = ["booked", "held", "done", "no_show", "canceled"] as const;

export function StatusLegend({ className }: { className?: string }) {
  const t = useT();
  return (
    <ul className={cn("flex flex-wrap items-center gap-x-4 gap-y-1 text-xs text-ink-soft", className)}>
      {SHOWN.map((s) => (
        <li key={s} className="flex items-center gap-1.5">
          <span aria-hidden className={cn("size-3 rounded-sm border", STATUS_CLASS[s])} />
          {t(`booking.status.${s}`)}
        </li>
      ))}
      <li className="flex items-center gap-1.5">
        <span aria-hidden className="size-3 rounded-sm bg-muted" />
        {t("cal.legend.noOneWorks")}
      </li>
    </ul>
  );
}
