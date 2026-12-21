import { useResource } from "@evinvest/api/react";
import { Badge, Button, Count, ToggleGroup, ToggleGroupItem, cn, toast } from "@evinvest/uikit";
import { ChevronLeft, ChevronRight, Globe, Settings } from "lucide-react";
import { useCallback, useState } from "react";

import { type Appointment, type Calendar, StatusLegend, addDays, dayHead, dayTitle, hhmm, initials, instantAt, mondayOf, rangeText, wallOf, windowOf, workerColor } from "@/entities/calendar";
import { useMe } from "@/entities/session";
import { api } from "@/shared/api";
import { useLocale, useT } from "@/shared/i18n";
import { gmbParam, useGmbs } from "@/shared/lib/gmbs";
import { openView, useViewParams } from "@/shared/lib/router";
import { DESKTOP_QUERY, useMediaQuery } from "@/shared/lib/use-media-query";
import { useNow } from "@/shared/lib/use-now";
import { useRereadOn } from "@/shared/lib/use-reread-on";
import { ErrorState } from "@/shared/ui/error-state";
import { PanelOverlay } from "@/shared/ui/panel-overlay";
import { ScreenFrame } from "@/shared/ui/screen-frame";

import { type Placed, gaps, gridHours, placeDay, spanOf, workedOn } from "../model/board";
import { useAssign } from "../model/use-assign";
import { AppointmentPanel } from "./appointment-panel";
import { FreeWeek } from "./free-week";
import { type BookTarget, BookDialog } from "./book-dialog";
import { CalendarPicker } from "./calendar-picker";
import { CalendarSettings } from "./calendar-settings";
import { type Cell, type Column, TimeGrid } from "./time-grid";
import { WaitingLeads } from "./waiting-leads";

type Mode = "week" | "day";

/** One calendar: its week (or one day, its workers as lanes), what waits to be booked, an appointment open. */
export function CalendarBoard({ calendar, calendars, onCreate }: { calendar: Calendar; calendars: Calendar[]; onCreate: (() => void) | null }) {
  const t = useT();
  const locale = useLocale();
  const me = useMe();
  const params = useViewParams("calendar");
  const isDesktop = useMediaQuery(DESKTOP_QUERY);
  const gmb = gmbParam(useGmbs());
  const tz = calendar.time_zone;
  const now = wallOf(useNow(30_000), tz);
  const day = params.day ?? now.date;
  const monday = mondayOf(day);
  const mode: Mode = params.mode ?? (isDesktop ? "week" : "day");
  const [page, setPage] = useState(false);
  const [book, setBook] = useState<BookTarget | null>(null);
  const [only, setOnly] = useState<number | null>(null);
  const [version, setVersion] = useState(0);
  const changed = useCallback(() => setVersion((v) => v + 1), []);
  const { assign } = useAssign(changed);
  const mayBook = api().mayCall("post", "/leads/{brand}/{lead}/booking/assign", me.permissions);

  const appts = useResource(api(), "/calendars/{id}/appointments", { params: { path: { id: calendar.id }, query: { ...windowOf(monday, 7), gmb } } });
  useRereadOn(version, appts.reload);
  const slots = useResource(api(), "/calendars/{id}/slots", { params: { path: { id: calendar.id }, query: { from: monday, days: 7 } } });
  useRereadOn(version, slots.reload);
  const free = new Map(slots.status === "ok" ? slots.data.days.map((d) => [d.date, new Map(d.starts.map((s) => [wallOf(s.start_at, tz).minutes, s.worker_ids]))]) : []);

  const lead = params.lead ?? null;
  /** The URL as the board stands, with `next` changed; `day: null` is today. */
  const go = (next: { day?: string | null; mode?: Mode; settings?: boolean; lead?: [string, string] | null }) => {
    const d = next.day === undefined ? params.day : next.day;
    const m = next.mode ?? params.mode;
    const l = next.lead === undefined ? lead : next.lead;
    const s = next.settings ?? params.settings === true;
    const at = { calendar: calendar.id, ...(d == null ? {} : { day: d }), ...(m === undefined ? {} : { mode: m }), ...(s ? { settings: true } : {}), ...(l === null ? {} : { lead: l }) };
    openView({ view: "calendar", params: at }, { replace: next.settings === undefined });
  };
  const openAppt = (a: Pick<Appointment, "brand" | "lead_id">) => go({ lead: [a.brand, a.lead_id] });
  const shift = (n: number) => go({ day: addDays(day, mode === "day" ? n : 7 * n) });
  const ghost = (cell: Cell) => {
    const who = free.get(cell.date)?.get(cell.minutes);
    if (who === undefined) return t("cal.book.ghost", { time: hhmm(cell.minutes) });
    const names = who
      .map((id) => {
        const w = calendar.workers.find((x) => x.worker_id === id);
        if (w === undefined) throw new Error(`worker ${id} is free in calendar ${calendar.id} without being in it`);
        return initials(w.name);
      })
      .join(", ");
    return t("cal.book.ghost.free", { time: hhmm(cell.minutes), n: who.length, names });
  };
  const freeLeft = slots.status === "ok" ? slots.data.days.reduce((n, d) => n + d.starts.length, 0) : null;

  const week = Array.from({ length: 7 }, (_, i) => addDays(monday, i));
  const all = appts.status === "ok" ? appts.data.appointments.filter((a) => a.booking.start_at !== null).map((a) => spanOf(a, calendar)) : [];
  const inWeek = all.filter((s) => s.date >= monday && s.date <= week[6]!);
  const shown = only === null ? inWeek : inWeek.filter((s) => s.appt.booking.worker_id === only);
  const counts = new Map<number, number>();
  for (const s of inWeek) if (s.appt.booking.worker_id !== null) counts.set(s.appt.booking.worker_id, (counts.get(s.appt.booking.worker_id) ?? 0) + 1);
  const active = calendar.workers.filter((w) => w.active && (only === null || w.worker_id === only));

  const columns: Column[] =
    mode === "week"
      ? week.map((d) => {
          const items = placeDay(shown.filter((s) => s.date === d));
          return {
            key: d,
            date: d,
            workerId: null,
            items,
            off: gaps(active.flatMap((w) => workedOn(calendar, w.worker_id, d)), 0, 24 * 60),
            head: (
              <span className="flex items-center justify-between gap-2">
                <span className={cn(d === now.date && "font-semibold text-ink")}>{dayHead(d, locale)}</span>
                <Count count={items.length} label={(n) => t("cal.jobs.count", { n })} />
              </span>
            ),
          };
        })
      : [
          ...active.map((w) => {
            const items = placeDay(shown.filter((s) => s.date === day && s.appt.booking.worker_id === w.worker_id));
            const off = workedOn(calendar, w.worker_id, day);
            return {
              key: String(w.worker_id),
              date: day,
              workerId: w.worker_id,
              items,
              off: gaps(off, 0, 24 * 60),
              head: (
                <span className="flex flex-col">
                  <span className="flex items-center justify-between gap-2">
                    <span className="flex items-center gap-1.5 font-medium text-ink">
                      <span aria-hidden className="size-2 rounded-full" style={{ background: workerColor(calendar.workers, w.worker_id) }} />
                      {w.name}
                    </span>
                    <Count count={items.length} label={(n) => t("cal.jobs.count", { n })} />
                  </span>
                  <span className="font-mono text-xs text-ink-soft">{off.length === 0 ? t("cal.lane.off") : off.map(([a, b]) => `${hhmm(a)}–${hhmm(b)}`).join(", ")}</span>
                </span>
              ),
            };
          }),
          ...unassigned(shown.filter((s) => s.date === day), day, t("cal.lane.nobody")),
        ];
  const placedShown = columns.flatMap((c) => c.items);
  const payUrl = lead === null || appts.status !== "ok" ? null : (appts.data.appointments.find((a) => a.brand === lead[0] && a.lead_id === lead[1])?.pay_url ?? null);
  const appointment = lead === null || appts.status !== "ok" ? null : (appts.data.appointments.find((a) => a.brand === lead[0] && a.lead_id === lead[1]) ?? null);
  const hours = gridHours(calendar, mode === "week" ? week : [day], placedShown);
  const booked = inWeek.filter((s) => s.appt.booking.status === "booked").length;
  const held = inWeek.filter((s) => s.appt.booking.status === "held").length;

  if (params.settings === true) return <CalendarSettings calendar={calendar} calendars={calendars} jobs={counts} onClose={() => go({ settings: false })} />;
  if (page && lead !== null)
    return (
      <AppointmentPanel
        key={lead.join("/")}
        calendar={calendar}
        leadRef={{ brand: lead[0], lead: lead[1] }}
        layout="page"
        payUrl={payUrl}
        appointment={appointment}
        onLayout={() => setPage(false)}
        onClose={() => {
          setPage(false);
          go({ lead: null });
        }}
        onChanged={changed}
      />
    );

  const title = mode === "week" ? rangeText(monday, week[6]!, locale) : dayTitle(day, locale);
  return (
    <ScreenFrame
      title={title}
      actions={
        <div className="flex flex-wrap items-center gap-2">
          <div className="flex items-center gap-1">
            <Button variant="ghost" size="sm" icon aria-label={t("cal.previous")} onClick={() => shift(-1)}>
              <ChevronLeft aria-hidden />
            </Button>
            <Button variant="ghost" size="sm" icon aria-label={t("cal.next")} onClick={() => shift(1)}>
              <ChevronRight aria-hidden />
            </Button>
          </div>
          <Button
            variant="outline"
            size="sm"
            onClick={() => go({ day: null })}
          >
            {t("cal.today")}
          </Button>
          <ToggleGroup type="single" variant="outline" size="sm" value={mode} onValueChange={(v) => (v === "week" || v === "day") && go({ mode: v })}>
            <ToggleGroupItem value="day">{t("cal.day")}</ToggleGroupItem>
            <ToggleGroupItem value="week">{t("cal.week")}</ToggleGroupItem>
          </ToggleGroup>
          <CalendarPicker calendar={calendar} calendars={calendars} onPick={(id) => openView({ view: "calendar", params: { calendar: id, ...(params.day === undefined ? {} : { day: params.day }), ...(params.mode === undefined ? {} : { mode: params.mode }) } }, { replace: false })} onCreate={onCreate} />
          <Badge tone="neutral" className="gap-1 font-mono">
            <Globe aria-hidden className="size-3" />
            {tz}
          </Badge>
          {calendar.can_edit && (
            <Button variant="ghost" size="sm" icon aria-label={t("cal.settings")} onClick={() => go({ settings: true })}>
              <Settings aria-hidden />
            </Button>
          )}
        </div>
      }
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap gap-1.5">
          <Button variant={only === null ? "secondary" : "outline"} size="sm" onClick={() => setOnly(null)}>
            {t("cal.workers.all")}
          </Button>
          {calendar.workers
            .filter((w) => w.active)
            .map((w) => (
              <Button key={w.worker_id} variant={only === w.worker_id ? "secondary" : "outline"} size="sm" onClick={() => setOnly(only === w.worker_id ? null : w.worker_id)}>
                <span aria-hidden className="size-2 rounded-full" style={{ background: workerColor(calendar.workers, w.worker_id) }} />
                {w.name}
                <Count count={counts.get(w.worker_id) ?? 0} label={(n) => t("cal.jobs.count", { n })} />
              </Button>
            ))}
        </div>
        <p className="text-sm text-ink-soft">{t(freeLeft === null ? "cal.summary" : "cal.summary.free", { booked, held, free: freeLeft ?? 0, workers: calendar.workers.filter((w) => w.active).length })}</p>
      </div>
      {appts.status === "error" && <ErrorState failure={appts.failure} onRetry={appts.reload} />}
      {slots.status === "error" && <ErrorState failure={slots.failure} onRetry={slots.reload} />}
      <div className="flex flex-col gap-4 xl:flex-row xl:items-start">
        <div className="flex min-w-0 flex-1 flex-col gap-2">
          {columns.length === 0 ? (
            <p className="rounded-lg border border-dashed border-border p-6 text-sm text-ink-soft">{t("cal.noWorkers")}</p>
          ) : (
            <TimeGrid
              calendar={calendar}
              columns={columns}
              hours={hours}
              now={now}
              selected={lead}
              onOpen={openAppt}
              onBook={mayBook ? (cell) => setBook({ cell }) : null}
              onDrop={mayBook ? (a, cell) => void moveTo(a, cell) : null}
              ghost={ghost}
            />
          )}
          <StatusLegend />
          {mayBook && <p className="text-xs text-ink-soft">{t(mode === "day" ? "cal.hint.day" : "cal.hint.week")}</p>}
        </div>
        <div className="flex flex-col gap-4 xl:w-80 xl:flex-none">
          <FreeWeek calendar={calendar} week={week} today={now.date} hours={hours} free={slots.status === "ok" ? free : null} onDay={(d) => go({ day: d, mode: "day" })} />
          <WaitingLeads calendar={calendar} version={version} mayBook={mayBook} onBook={(l) => setBook({ lead: l })} />
        </div>
      </div>
      {book !== null && <BookDialog calendar={calendar} target={book} today={now.date} onClose={() => setBook(null)} onBooked={changed} />}
      <PanelOverlay open={lead !== null && !page} onOpenChange={(o) => !o && go({ lead: null })} title={t("cal.appointment")} desktop="sheet">
        {lead !== null && (
          <AppointmentPanel
            key={lead.join("/")}
            calendar={calendar}
            leadRef={{ brand: lead[0], lead: lead[1] }}
            layout="sheet"
            payUrl={payUrl}
            appointment={appointment}
            onLayout={() => setPage(true)}
            onClose={() => go({ lead: null })}
            onChanged={changed}
          />
        )}
      </PanelOverlay>
    </ScreenFrame>
  );

  /** Dropped on a cell: the slot moved there, given to the lane's worker (in a day's lanes) or kept with its own. */
  async function moveTo(a: Appointment, cell: Cell) {
    const worker = cell.workerId ?? a.booking.worker_id;
    const start = instantAt(tz, cell.date, cell.minutes);
    if (worker === null) return toast.error(t("cal.drop.noWorker"));
    if (start === null) return toast.error(t("cal.skipped"));
    await assign({ brand: a.brand, lead: a.lead_id }, { worker_id: worker, start_at: start });
  }
}

/** Slots of the day given to nobody (a provider's, or set by hand): a lane of their own, when there are any. */
function unassigned(spans: Omit<Placed, "col" | "cols">[], day: string, title: string): Column[] {
  const items = placeDay(spans.filter((s) => s.appt.booking.worker_id === null));
  return items.length === 0 ? [] : [{ key: "nobody", date: day, workerId: null, items, off: [], head: <span className="font-medium text-ink-soft">{title}</span> }];
}
