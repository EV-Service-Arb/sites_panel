import { BottomTabBar, cn } from "@evinvest/uikit";
import { CalendarDays, CalendarRange, User } from "lucide-react";

import { useT } from "@/shared/i18n";
import { type ViewParams, hrefOf } from "@/shared/lib/router";
import { DESKTOP_QUERY, useMediaQuery } from "@/shared/lib/use-media-query";

type Tab = NonNullable<ViewParams<"jobs">["tab"]> | "today";

const TABS = [
  { id: "today", icon: CalendarDays },
  { id: "week", icon: CalendarRange },
  { id: "me", icon: User },
] as const;

/** A worker's three screens (Figma J1, N1, N2): the phone's bottom bar, a row of tabs on a desktop. */
export function JobsTabs({ at }: { at: Tab }) {
  const t = useT();
  const isDesktop = useMediaQuery(DESKTOP_QUERY);
  const items = TABS.map((x) => ({
    id: x.id,
    href: hrefOf({ view: "jobs", params: x.id === "today" ? {} : { tab: x.id } }),
    label: t(`jobs.tab.${x.id}`),
    description: t(`jobs.tab.${x.id}.about`),
    icon: x.icon,
    match: () => x.id === at,
  }));
  if (isDesktop)
    return (
      <nav aria-label={t("jobs.tabs")} className="flex gap-0.5 rounded-md bg-muted p-0.5">
        {items.map((x) => (
          <a key={x.id} href={x.href} aria-current={x.id === at ? "page" : undefined} className={cn("rounded-sm px-3 py-1 text-sm", x.id === at ? "bg-primary text-on-primary" : "text-ink-mid hover:bg-hover hover:text-ink")}>
            {x.label}
          </a>
        ))}
      </nav>
    );
  return <BottomTabBar aria-label={t("jobs.tabs")} items={items} pathname="" className="fixed inset-x-0 bottom-0 z-40 border-t border-border bg-background" />;
}
