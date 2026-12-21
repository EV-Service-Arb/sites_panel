import { useResource } from "@evinvest/api/react";
import { Settled, Skeleton } from "@evinvest/uikit";
import { useState } from "react";

import type { Calendar } from "@/entities/calendar";
import { CalendarTabs, pct } from "@/entities/routing";
import { api } from "@/shared/api";
import type { RoutingStanding } from "@/shared/api/schema";
import { useLocale, useT } from "@/shared/i18n";
import { gmbParam, useGmbs } from "@/shared/lib/gmbs";
import { formatDay } from "@/shared/lib/format";
import { useViewParams } from "@/shared/lib/router";
import { DESKTOP_QUERY, useMediaQuery } from "@/shared/lib/use-media-query";
import { EmptyState } from "@/shared/ui/empty-state";
import { ErrorState } from "@/shared/ui/error-state";
import { ScreenFrame } from "@/shared/ui/screen-frame";

import { type Request, NextRequest } from "./next-request";
import { RoutingSettings } from "./routing-settings";
import { Standing } from "./standing";
import { WeeklyShares } from "./weekly-shares";

/** A calendar's routing (Figma R1): how its workers stand, who the next request would go to, its settings. */
export function RoutingView() {
  const t = useT();
  const params = useViewParams("routing");
  const calendars = useResource(api(), "/calendars", { params: { query: { gmb: gmbParam(useGmbs()) } } });
  const standing = useResource(api(), "/calendars/{id}/routing", { params: { path: { id: params.calendar } } });
  const calendar = calendars.status === "ok" ? calendars.data.calendars.find((c) => c.id === params.calendar) : undefined;
  if (calendars.status === "ok" && calendar === undefined)
    return (
      <ScreenFrame title={t("routing.title")}>
        <EmptyState title={t("routing.notFound")} description={t("routing.notFound.body")} />
      </ScreenFrame>
    );
  const failed = calendars.status === "error" ? calendars : standing.status === "error" ? standing : null;
  if (calendar === undefined || standing.status !== "ok")
    return (
      <ScreenFrame title={t("routing.title")}>
        <Settled loading={failed === null} skeleton={<Skeleton className="h-96 w-full" />}>
          {failed !== null && <ErrorState failure={failed.failure} onRetry={failed.reload} />}
        </Settled>
      </ScreenFrame>
    );
  return <Routing calendar={calendar} standing={standing.data} reload={() => (calendars.reload(), standing.reload())} />;
}

function Routing({ calendar, standing, reload }: { calendar: Calendar; standing: RoutingStanding; reload: () => void }) {
  const t = useT();
  const locale = useLocale();
  const isDesktop = useMediaQuery(DESKTOP_QUERY);
  const [request, setRequest] = useState<Request | null>(null);
  const r = standing.routing;
  const rev = t("routing.rev", { n: standing.revision, by: standing.revised_by, at: formatDay(standing.revised_at.slice(0, 10), locale) });
  const exploit = pct((10_000 - r.explore_bp) * 100, locale);
  const explore = pct(r.explore_bp * 100, locale);
  const next = <NextRequest calendar={calendar} standing={standing} onRequest={setRequest} compact={!isDesktop} />;
  const table = <Standing calendar={calendar} standing={standing} request={request} onSaved={reload} />;
  if (!isDesktop)
    return (
      <ScreenFrame title={t("routing.title")} description={t("routing.phone.sub", { cal: calendar.name, eps: explore, n: standing.revision })} actions={<CalendarTabs calendar={calendar} at="routing" />}>
        {next}
        {table}
        <RoutingSettings calendar={calendar} standing={standing} />
      </ScreenFrame>
    );
  return (
    <ScreenFrame
      title={t("routing.title")}
      actions={
        <div className="flex items-center gap-3">
          <span className="rounded-md border border-border px-2.5 py-1 text-sm text-ink">
            {calendar.name} <span className="text-ink-soft">· {calendar.time_zone}</span>
          </span>
          <CalendarTabs calendar={calendar} at="routing" />
          <span className="font-mono text-xs text-ink-faint">{rev}</span>
        </div>
      }
    >
      <p className="text-sm text-ink-mid">{t("routing.rule", { exploit, explore })}</p>
      <div className="@container">
      <div className="flex flex-col gap-4 @4xl:flex-row @4xl:items-start">
        <div className="flex min-w-0 flex-1 flex-col gap-4">
          {table}
          <WeeklyShares calendar={calendar} standing={standing} />
        </div>
        <div className="flex flex-col gap-4 @4xl:w-80 @4xl:flex-none">
          {next}
          <RoutingSettings calendar={calendar} standing={standing} />
        </div>
      </div>
      </div>
    </ScreenFrame>
  );
}
