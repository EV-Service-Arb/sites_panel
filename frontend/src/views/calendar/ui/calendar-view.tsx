import { useResource } from "@evinvest/api/react";
import { Button, Settled, Skeleton } from "@evinvest/uikit";
import { Plus } from "lucide-react";
import { useState } from "react";

import { useMe } from "@/entities/session";
import { api } from "@/shared/api";
import { useT } from "@/shared/i18n";
import { gmbParam, useGmbs } from "@/shared/lib/gmbs";
import { openView, useViewParams } from "@/shared/lib/router";
import { EmptyState } from "@/shared/ui/empty-state";
import { ErrorState } from "@/shared/ui/error-state";
import { ScreenFrame } from "@/shared/ui/screen-frame";

import { CalendarBoard } from "./calendar-board";
import { NewCalendar } from "./calendar-settings";

/** The calendars of the host's selection; the one the URL names (else the first) as a week or a day. */
export function CalendarView() {
  const t = useT();
  const me = useMe();
  const params = useViewParams("calendar");
  const calendars = useResource(api(), "/calendars", { params: { query: { gmb: gmbParam(useGmbs()) } } });
  const [creating, setCreating] = useState(false);
  const mayCreate = api().mayCall("post", "/calendars", me.permissions);
  const create = mayCreate ? (
    <Button variant="outline" onClick={() => setCreating(true)}>
      <Plus aria-hidden />
      {t("cal.new")}
    </Button>
  ) : undefined;

  if (calendars.status !== "ok")
    return (
      <ScreenFrame title={t("cal.title")}>
        <Settled loading={calendars.status === "loading"} skeleton={<Skeleton className="h-96 w-full" />}>
          {calendars.status === "error" && <ErrorState failure={calendars.failure} onRetry={calendars.reload} />}
        </Settled>
      </ScreenFrame>
    );
  const list = calendars.data.calendars;
  if (creating)
    return (
      <NewCalendar
        calendars={list}
        onClose={(id) => {
          setCreating(false);
          if (id !== null) openView({ view: "calendar", params: { calendar: id } }, { replace: false });
        }}
      />
    );
  const calendar = params.calendar === undefined ? list[0] : list.find((c) => c.id === params.calendar);
  if (calendar === undefined)
    return (
      <ScreenFrame title={t("cal.title")}>
        <EmptyState title={t(list.length === 0 ? "cal.empty" : "cal.notFound")} description={t(list.length === 0 ? "cal.empty.body" : "cal.notFound.body")}>
          {create}
        </EmptyState>
      </ScreenFrame>
    );
  return <CalendarBoard key={calendar.id} calendar={calendar} calendars={list} onCreate={mayCreate ? () => setCreating(true) : null} />;
}
