import { useResource } from "@evinvest/api/react";
import { Button, Settled, Skeleton } from "@evinvest/uikit";
import { ChevronLeft, ChevronRight, Clock } from "lucide-react";
import { useMemo, useState } from "react";

import { type Span, addDays, dayTitle, hhmm, mondayOf, offOn, rangeText, wallOf, windowOf } from "@/entities/calendar";
import { api } from "@/shared/api";
import type { JobsMe, OwnCalendar } from "@/shared/api/schema";
import { useLocale, useT } from "@/shared/i18n";
import { openView, useViewParams } from "@/shared/lib/router";
import { useNow } from "@/shared/lib/use-now";
import { ErrorState } from "@/shared/ui/error-state";
import { ScreenFrame } from "@/shared/ui/screen-frame";

import { freeOn } from "../model/free";
import { type Slotted, isClosed, keyOf, slotted, stageOf } from "../model/job";
import { type Open, OpenJob, TabBarRoom } from "./open-job";
import { JobRow, SectionTitle } from "./parts";
import { JobsTabs } from "./tabs";

/** A worker's week (Figma N1): their jobs by day, the free time between them, the days they do not work. */
export function WeekScreen() {
  const t = useT();
  const me = useResource(api(), "/jobs/me", {});
  if (me.status !== "ok")
    return (
      <ScreenFrame title={t("jobs.week.title")} actions={<JobsTabs at="week" />}>
        <Settled loading={me.status === "loading"} skeleton={<Skeleton className="h-64 w-full" />}>
          {me.status === "error" && <ErrorState failure={me.failure} onRetry={me.reload} />}
        </Settled>
      </ScreenFrame>
    );
  return <Week me={me.data} />;
}

function Week({ me }: { me: JobsMe }) {
  const t = useT();
  const locale = useLocale();
  const now = useNow(60_000);
  const params = useViewParams("jobs");
  // The days are the worker's calendars' clock; a worker in none reads the phone's.
  const tz = me.calendars[0]?.time_zone ?? Intl.DateTimeFormat().resolvedOptions().timeZone;
  const today = wallOf(now, tz).date;
  const monday = mondayOf(params.day ?? today);
  const range = useMemo(() => windowOf(monday, 7), [monday]);
  const jobs = useResource(api(), "/jobs", { params: { query: range } });
  const [open, setOpen] = useState<Open | null>(null);
  const toWeek = (day: string | undefined) => openView({ view: "jobs", params: day === undefined ? { tab: "week" } : { tab: "week", day } }, { replace: true });
  const title = me.worker?.name ?? t("jobs.week.title");

  if (jobs.status !== "ok")
    return (
      <ScreenFrame title={title} actions={<JobsTabs at="week" />}>
        <Settled loading={jobs.status === "loading"} skeleton={<Skeleton className="h-64 w-full" />}>
          {jobs.status === "error" && <ErrorState failure={jobs.failure} onRetry={jobs.reload} />}
        </Settled>
      </ScreenFrame>
    );
  const list = jobs.data.jobs.map(slotted).sort((a, b) => a.start.localeCompare(b.start));
  const shown = open && list.find((j) => keyOf(j) === open.key);
  if (shown && open) {
    if (me.worker === null) throw new Error("jobs without a worker");
    const after = list.find((j) => j.day === shown.day && j !== shown && !isClosed(stageOf(j)) && stageOf(j) !== "held") ?? null;
    return <OpenJob job={shown} at={open.at} worker={me.worker.name} now={now} after={after} go={(j, at = "job") => setOpen({ key: keyOf(j), at })} onBack={() => setOpen(null)} reload={jobs.reload} />;
  }
  const days = Array.from({ length: 7 }, (_, i) => addDays(monday, i));
  const counted = list.filter((j) => j.booking.status !== "canceled" && days.includes(j.day));
  return (
    <ScreenFrame title={title} description={t("jobs.week.sub", { range: rangeText(monday, addDays(monday, 6), locale), n: counted.length })} actions={<JobsTabs at="week" />}>
      <div className="mx-auto flex w-full max-w-md flex-col gap-5">
        <div className="flex items-center gap-2">
          <Button variant="ghost" size="sm" aria-label={t("jobs.week.prev")} onClick={() => toWeek(addDays(monday, -7))}>
            <ChevronLeft aria-hidden />
          </Button>
          <span className="flex-1 text-center text-sm font-semibold text-ink">{monday === mondayOf(today) ? t("jobs.week.this") : rangeText(monday, addDays(monday, 6), locale)}</span>
          {monday !== mondayOf(today) && (
            <Button variant="outline" size="sm" onClick={() => toWeek(undefined)}>
              {t("jobs.week.this")}
            </Button>
          )}
          <Button variant="ghost" size="sm" aria-label={t("jobs.week.next")} onClick={() => toWeek(addDays(monday, 7))}>
            <ChevronRight aria-hidden />
          </Button>
        </div>
        {me.worker === null && <p className="text-sm text-ink-soft">{t("jobs.noWorker")}</p>}
        {days.map((d) => (
          <Day key={d} date={d} today={today} now={now} nowMinutes={wallOf(now, tz).minutes} calendars={me.calendars} jobs={list.filter((j) => j.day === d && j.booking.status !== "canceled")} all={list} onOpen={(j) => setOpen({ key: keyOf(j), at: "job" })} title={dayTitle(d, locale)} />
        ))}
      </div>
      <TabBarRoom />
    </ScreenFrame>
  );
}

type Entry = { at: number; job: Slotted } | { at: number; free: Span; calendar: OwnCalendar | null };

function Day({ date, today, now, nowMinutes, calendars, jobs, all, onOpen, title }: { date: string; today: string; now: number; nowMinutes: number; calendars: readonly OwnCalendar[]; jobs: readonly Slotted[]; all: readonly Slotted[]; onOpen: (j: Slotted) => void; title: string }) {
  const t = useT();
  const named = calendars.length > 1;
  // Free time behind the clock is no use to anyone: today's starts now, past days show none.
  const frees: Entry[] =
    date < today
      ? []
      : calendars.flatMap((c) =>
          freeOn(c, date, all)
            .map(([from, to]): Span => [date === today ? Math.max(from, nowMinutes) : from, to])
            .filter(([from, to]) => to > from)
            .map((free) => ({ at: free[0], free, calendar: named ? c : null })),
        );
  const entries: Entry[] = [...jobs.map((job) => ({ at: wallOf(job.start, job.tz).minutes, job })), ...frees].sort((a, b) => a.at - b.at);
  const off = calendars.some((c) => offOn(c.time_off, c.time_zone, date).some(([from, to]) => from === 0 && to === 24 * 60));
  const empty = entries.length === 0 && (date < today ? t("jobs.week.none") : off ? t("jobs.week.off") : calendars.some((c) => c.active) ? t("jobs.week.notWorking") : t("jobs.week.paused"));
  return (
    <section className="flex flex-col gap-2">
      <SectionTitle end={jobs.length > 0 ? t("jobs.count.short", { n: jobs.length }) : undefined}>{date === today ? t("jobs.week.today", { day: title }) : title}</SectionTitle>
      {empty && <p className="text-sm text-ink-soft">{empty}</p>}
      <ul className="flex flex-col gap-2">
        {entries.map((e) =>
          "job" in e ? (
            <JobRow key={keyOf(e.job)} job={e.job} now={now} onOpen={() => onOpen(e.job)} />
          ) : (
            <li key={`free-${e.calendar?.calendar_id ?? ""}-${e.at}`} className="flex items-center gap-2 px-0.5 text-sm text-positive-ink">
              <Clock aria-hidden className="size-4" />
              {t("jobs.week.free", { from: hhmm(e.free[0]), to: hhmm(e.free[1]) })}
              {e.calendar && <span className="text-ink-soft">· {e.calendar.name}</span>}
            </li>
          ),
        )}
      </ul>
    </section>
  );
}
