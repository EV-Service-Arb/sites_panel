import { cn } from "@evinvest/uikit";
import type { ComponentProps } from "react";

import { useLocale, useT } from "@/shared/i18n";

import { type Routed, type WhyKind, chosenOf, pct, whyKind } from "../lib/why";

const TONE: Record<WhyKind, string> = {
  exploit: "border-tint-primary-edge bg-tint-primary-fill text-primary-ink",
  explore: "border-chart-6/40 bg-chart-6/10 text-chart-6",
  only: "border-tint-neutral-edge bg-tint-neutral-fill text-ink-soft",
  operator: "border-tint-info-edge bg-tint-info-fill text-accent-info-ink",
  none: "border-border-subtle bg-transparent text-ink-faint",
};

/** The routing why as a tag (Figma 7:52): what an appointment, a pick row or a worker's history shows of it. */
export function WhyChip({ kind, label, className, ...props }: { kind: WhyKind; label: string } & ComponentProps<"span">) {
  return (
    <span className={cn("inline-flex items-center gap-1.5 rounded-sm border px-2 py-0.5 font-mono text-xs font-medium whitespace-nowrap", TONE[kind], className)} {...props}>
      <span aria-hidden className={cn("size-1.5 flex-none rounded-xs bg-current", kind === "explore" && "rotate-45")} />
      {label}
    </span>
  );
}

/** The chip's words for an appointment's routing. */
export function useWhyLabel(routed: Routed): { kind: WhyKind; label: string } {
  const t = useT();
  const locale = useLocale();
  const kind = whyKind(routed);
  const pick = routed.pick;
  switch (kind) {
    case "exploit":
      if (pick === null) throw new Error("an exploit why without its pick");
      return { kind, label: t("routing.why.exploit", { p: pct(chosenOf(pick).p_ppm, locale) }) };
    case "explore":
      if (pick === null) throw new Error("an explore why without its pick");
      return { kind, label: t("routing.why.explore", { n: pick.candidates.length }) };
    default:
      return { kind, label: t(`routing.why.${kind}`) };
  }
}
