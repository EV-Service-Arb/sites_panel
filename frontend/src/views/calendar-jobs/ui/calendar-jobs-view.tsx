import { useResource } from "@evinvest/api/react";
import { Button, Settled, Skeleton, ToggleGroup, ToggleGroupItem, cn } from "@evinvest/uikit";
import { ChevronLeft, ChevronRight } from "lucide-react";
import { useMemo } from "react";

import { type Appointment, type Calendar, addDays, dayTitle, hhmm, mondayOf, rangeText, wallOf, windowOf, workerColor } from "@/entities/calendar";
import { BookingBadge, contactOf } from "@/entities/lead";
import { CalendarTabs, WhyChip, useWhyLabel } from "@/entities/routing";
import { api } from "@/shared/api";
import { useLocale, useT } from "@/shared/i18n";
import { gmbParam, useGmbs } from "@/shared/lib/gmbs";
import { type ViewParams, hrefOf, openView, useViewParams } from "@/shared/lib/router";
import { DESKTOP_QUERY, useMediaQuery } from "@/shared/lib/use-media-query";
import { useNow } from "@/shared/lib/use-now";
import { EmptyState } from "@/shared/ui/empty-state";
import { ErrorState } from "@/shared/ui/error-state";
import { ScreenFrame } from "@/shared/ui/screen-frame";

type Show = ViewParams<"calendar_jobs">["show"];

const CLOSED = new Set(["done", "no_show"]);

/** A calendar's jobs by day (Figma N4, N5): the list the board is not, a row opening the job on the board. */
export function CalendarJobsView() {
  const t = useT();
  const params = useViewParams("calendar_jobs");
  const calendars = useResource(api(), "/calendars", { params: { query: { gmb: gmbParam(useGmbs()) } } });
  if (calendars.status !== "ok")
    return (
      <ScreenFrame title={t("calJobs.title")}>
        <Settled loading={calendars.status === "loading"} skeleton={<Skeleton className="h-96 w-full" />}>
          {calendars.status === "error" && <ErrorState failure={calendars.failure} onRetry={calendars.reload} />}
        </Settled>
      </ScreenFrame>
    );
  const calendar = calendars.data.calendars.find((c) => c.id === params.calendar);
  if (calendar === undefined)
    return (
      <ScreenFrame title={t("calJobs.title")}>
        <EmptyState title={t("routing.notFound")} description={t("routing.notFound.body")} />
      </ScreenFrame>
    );
  return <Jobs calendar={calendar} day={params.day ?? undefined} show={params.show} />;
}

function Jobs({ calendar, day, show }: { calendar: Calendar; day: string | undefined; show: Show }) {
  const t = useT();
  const locale = useLocale();
  const now = useNow(60_000);
  const isDesktop = useMediaQuery(DESKTOP_QUERY);
  const tz = calendar.time_zone;
  const today = wallOf(now, tz).date;
  const monday = mondayOf(day ?? today);
  const range = useMemo(() => windowOf(monday, 7), [monday]);
  const read = useResource(api(), "/calendars/{id}/appointments", { params: { path: { id: calendar.id }, query: { ...range, gmb: gmbParam(useGmbs()) } } });
  const go = (next: { day?: string | undefined; show?: Show }) => {
    const d = "day" in next ? next.day : day;
    const s = "show" in next ? next.show : show;
    openView({ view: "calendar_jobs", params: { calendar: calendar.id, ...(d !== undefined && { day: d }), ...(s !== undefined && { show: s }) } }, { replace: true });
  };
  const days = Array.from({ length: 7 }, (_, i) => addDays(monday, i));
  const sunday = days[6] as string;
  const filters = (
    <div className="flex flex-wrap items-center gap-2">
      <ToggleGroup type="single" variant="outline" size="sm" value={show ?? "all"} onValueChange={(v) => (v === "coming" || v === "closed" ? go({ show: v }) : v === "all" && go({ show: undefined }))}>
        <ToggleGroupItem value="coming">{t("calJobs.show.coming")}</ToggleGroupItem>
        <ToggleGroupItem value="closed">{t("calJobs.show.closed")}</ToggleGroupItem>
        <ToggleGroupItem value="all">{t("calJobs.show.all")}</ToggleGroupItem>
      </ToggleGroup>
      <span className="flex items-center">
        <Button variant="ghost" size="sm" icon aria-label={t("cal.previous")} onClick={() => go({ day: addDays(monday, -7) })}>
          <ChevronLeft aria-hidden />
        </Button>
        <span className="min-w-28 text-center text-sm font-semibold text-ink">{rangeText(monday, sunday, locale)}</span>
        <Button variant="ghost" size="sm" icon aria-label={t("cal.next")} onClick={() => go({ day: addDays(monday, 7) })}>
          <ChevronRight aria-hidden />
        </Button>
      </span>
      {monday !== mondayOf(today) && (
        <Button variant="outline" size="sm" onClick={() => go({ day: undefined })}>
          {t("calJobs.thisWeek")}
        </Button>
      )}
    </div>
  );
  const frame = (body: React.ReactNode, sub?: string) => (
    <ScreenFrame
      title={t("calJobs.title")}
      {...(sub !== undefined && { description: sub })}
      actions={
        <div className="flex flex-wrap items-center gap-3">
          {isDesktop && (
            <span className="rounded-md border border-border px-2.5 py-1 text-sm text-ink">
              {calendar.name} <span className="text-ink-soft">· {tz}</span>
            </span>
          )}
          <CalendarTabs calendar={calendar} at="jobs" />
        </div>
      }
    >
      {filters}
      {body}
    </ScreenFrame>
  );
  if (read.status !== "ok") return frame(<Settled loading={read.status === "loading"} skeleton={<Skeleton className="h-96 w-full" />}>{read.status === "error" && <ErrorState failure={read.failure} onRetry={read.reload} />}</Settled>);
  const placed = read.data.appointments
    .filter((a) => a.booking.start_at !== null && a.booking.status !== "canceled")
    .filter((a) => (show === "coming" ? !CLOSED.has(a.booking.status) : show === "closed" ? CLOSED.has(a.booking.status) : true))
    .map((a) => ({ a, at: wallOf(a.booking.start_at as string, tz) }))
    .filter((x) => x.at.date >= monday && x.at.date <= sunday)
    .sort((x, y) => x.at.date.localeCompare(y.at.date) || x.at.minutes - y.at.minutes);
  const byDay = days.map((d) => ({ d, rows: placed.filter((x) => x.at.date === d) })).filter((g) => g.rows.length > 0);
  const sub = t("calJobs.sub", { n: placed.length, cal: calendar.name });
  if (byDay.length === 0) return frame(<EmptyState title={t("calJobs.none")} />, sub);
  return frame(
    <div className={cn("flex flex-col", isDesktop ? "@container overflow-hidden rounded-lg border border-border" : "gap-4")}>
      {byDay.map(({ d, rows }) => (
        <section key={d} className="flex flex-col">
          <h2 className={cn("flex items-center gap-2 text-sm", isDesktop ? "border-t border-border-subtle bg-muted px-4 py-1.5 first:border-t-0" : "pb-1.5")}>
            <span className="font-semibold text-ink">{d === today ? t("jobs.week.today", { day: dayTitle(d, locale) }) : dayTitle(d, locale)}</span>
            <span className="text-ink-soft">{t("cal.jobs.count", { n: rows.length })}</span>
          </h2>
          <ul className={cn("flex flex-col", !isDesktop && "gap-2")}>
            {rows.map(({ a, at }) => (
              <Row key={`${a.brand}/${a.lead_id}`} a={a} calendar={calendar} time={hhmm(at.minutes)} day={d} wide={isDesktop} />
            ))}
          </ul>
        </section>
      ))}
    </div>,
    sub,
  );
}

function Row({ a, calendar, time, day, wide }: { a: Appointment; calendar: Calendar; time: string; day: string; wide: boolean }) {
  const t = useT();
  const why = useWhyLabel(a);
  const c = contactOf(a.pii);
  const worker = calendar.workers.find((w) => w.worker_id === a.booking.worker_id);
  const href = hrefOf({ view: "calendar", params: { calendar: calendar.id, day, mode: "day", lead: [a.brand, a.lead_id] } });
  const who = c.name ?? c.phone ?? a.lead_id;
  const dot = worker === undefined ? <span aria-hidden className="size-2 flex-none rounded-full border border-ink-faint" /> : <span aria-hidden className="size-2 flex-none rounded-full" style={{ background: workerColor(calendar.workers, worker.worker_id) }} />;
  if (wide)
    return (
      <li className="border-t border-border-subtle">
        <a href={href} className="flex items-center gap-3 px-4 py-2 text-sm hover:bg-hover">
          <span className="w-14 flex-none font-mono text-ink">{time}</span>
          <span className="flex w-36 flex-none items-center gap-2 truncate text-ink">
            {dot}
            {worker?.name ?? t("calJobs.unassigned")}
          </span>
          <span className="min-w-0 flex-1 truncate font-semibold text-ink">{who}</span>
          <span className="hidden min-w-0 flex-1 truncate text-ink-soft @3xl:block">{[c.need, a.postal_code].filter(Boolean).join(" · ")}</span>
          <span className="flex w-28 flex-none">
            <BookingBadge booking={a.booking} />
          </span>
          <WhyChip kind={why.kind} label={why.label} className="hidden flex-none @4xl:inline-flex" />
        </a>
      </li>
    );
  return (
    <li>
      <a href={href} className="flex items-center gap-3 rounded-lg border border-border bg-card p-3">
        <span className="font-mono text-sm text-ink">{time}</span>
        {dot}
        <span className="flex min-w-0 flex-1 flex-col">
          <span className="truncate text-sm font-semibold text-ink">{who}</span>
          <span className="truncate text-xs text-ink-soft">{[worker?.name.split(" ")[0] ?? t("calJobs.unassigned"), c.need, a.postal_code].filter(Boolean).join(" · ")}</span>
        </span>
        <BookingBadge booking={a.booking} />
      </a>
    </li>
  );
}
