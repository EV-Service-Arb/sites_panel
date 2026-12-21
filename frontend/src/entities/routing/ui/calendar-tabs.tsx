import { cn } from "@evinvest/uikit";
import { ArrowUpRight } from "lucide-react";

import type { Calendar } from "@/entities/calendar";
import { host } from "@/shared/config/host";
import { useT } from "@/shared/i18n";
import { type ViewAt, hrefOf } from "@/shared/lib/router";

/** The host's coverage map of a calendar; null: the host has none. */
export const coverageHref = (calendar: number) => host().coverageHref?.replaceAll("{calendar}", String(calendar)) ?? null;

type Tab = "board" | "routing" | "jobs" | "settings";

/** A calendar's pages side by side: its board, its routing, its jobs, its coverage on the host's map, its settings. */
export function CalendarTabs({ calendar, at }: { calendar: Calendar; at: Tab }) {
  const t = useT();
  const coverage = coverageHref(calendar.id);
  const tabs: { key: Tab | "coverage"; href: string }[] = [
    { key: "board", href: hrefOf({ view: "calendar", params: { calendar: calendar.id } }) },
    { key: "routing", href: hrefOf({ view: "routing", params: { calendar: calendar.id } }) },
    { key: "jobs", href: hrefOf({ view: "calendar_jobs", params: { calendar: calendar.id } }) },
    ...(coverage === null ? [] : [{ key: "coverage" as const, href: coverage }]),
    ...(calendar.can_edit ? [{ key: "settings" as const, href: hrefOf({ view: "calendar", params: { calendar: calendar.id, settings: true } } satisfies ViewAt) }] : []),
  ];
  return (
    <nav aria-label={t("routing.tabs")} className="flex gap-0.5 overflow-x-auto rounded-md bg-muted p-0.5">
      {tabs.map((tab) => (
        <a
          key={tab.key}
          href={tab.href}
          aria-current={tab.key === at ? "page" : undefined}
          className={cn("flex items-center gap-1 rounded-sm px-3 py-1 text-sm whitespace-nowrap", tab.key === at ? "bg-primary text-on-primary" : "text-ink-mid hover:bg-hover hover:text-ink")}
        >
          {t(`routing.tab.${tab.key}`)}
          {tab.key === "coverage" && <ArrowUpRight aria-hidden className="size-3.5" />}
        </a>
      ))}
    </nav>
  );
}
