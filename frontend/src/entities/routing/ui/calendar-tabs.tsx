import { cn } from "@evinvest/uikit";

import type { Calendar } from "@/entities/calendar";
import { useT } from "@/shared/i18n";
import { type ViewAt, hrefOf } from "@/shared/lib/router";

/** A calendar's pages side by side: its board, its routing, its settings. */
export function CalendarTabs({ calendar, at }: { calendar: Calendar; at: "board" | "routing" | "settings" }) {
  const t = useT();
  const tabs: { key: typeof at; to: ViewAt }[] = [
    { key: "board", to: { view: "calendar", params: { calendar: calendar.id } } },
    { key: "routing", to: { view: "routing", params: { calendar: calendar.id } } },
    ...(calendar.can_edit ? [{ key: "settings" as const, to: { view: "calendar", params: { calendar: calendar.id, settings: true } } satisfies ViewAt }] : []),
  ];
  return (
    <nav aria-label={t("routing.tabs")} className="flex gap-0.5 rounded-md bg-muted p-0.5">
      {tabs.map((tab) => (
        <a
          key={tab.key}
          href={hrefOf(tab.to)}
          aria-current={tab.key === at ? "page" : undefined}
          className={cn("rounded-sm px-3 py-1 text-sm", tab.key === at ? "bg-primary text-on-primary" : "text-ink-mid hover:bg-hover hover:text-ink")}
        >
          {t(`routing.tab.${tab.key}`)}
        </a>
      ))}
    </nav>
  );
}
