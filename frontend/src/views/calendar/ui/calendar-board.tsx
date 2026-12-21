import { useResource } from "@evinvest/api/react";
import { Button, Input, ToggleGroup, ToggleGroupItem, cn } from "@evinvest/uikit";
import { ChevronLeft, ChevronRight, Settings } from "lucide-react";
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";

import { type Appointment, type Calendar, addDays, dayTitle, hhmm, mondayOf, rangeText, wallOf, windowOf } from "@/entities/calendar";
import { type Lead, contactOf } from "@/entities/lead";
import { useMe } from "@/entities/session";
import { api } from "@/shared/api";
import { useLocale, useT } from "@/shared/i18n";
import { gmbParam, useGmbs } from "@/shared/lib/gmbs";
import { openView, useViewParams } from "@/shared/lib/router";
import { useMediaQuery } from "@/shared/lib/use-media-query";
import { useNow } from "@/shared/lib/use-now";
import { useRereadOn } from "@/shared/lib/use-reread-on";
import { ErrorState } from "@/shared/ui/error-state";
import { PanelOverlay } from "@/shared/ui/panel-overlay";

import { spanOf, workedOn } from "../model/board";
import { needsOf } from "../model/needs";
import { type Dragged, usePlace } from "../model/use-place";
import { type Target, verdictOf } from "../model/rules";
import { matches, useWaiting } from "../model/use-waiting";
import { unclosed } from "./appointment-block";
import { AppointmentPanel } from "./appointment-panel";
import { CalendarPicker } from "./calendar-picker";
import { CalendarSettings } from "./calendar-settings";
import { Lanes } from "./lanes";
import { Tag, useWish } from "./parts";
import { PhoneBoard } from "./phone-board";
import { Rails } from "./rails";
import { SplitMap } from "./split-map";
import { StartsPicker } from "./starts-picker";
import { Week } from "./week";

type Mode = "week" | "day";

/** Wide enough for the rail beside the lanes; narrower, the phone's board (Figma P1). */
const BOARD_QUERY = "(min-width: 1024px)";

/** One calendar's dispatch board (Figma D1–D4, P1–P2): its day in worker lanes or its week by worker, what needs the operator, the leads waiting, a job open. */
export function CalendarBoard({ calendar, calendars, onCreate }: { calendar: Calendar; calendars: Calendar[]; onCreate: (() => void) | null }) {
  const t = useT();
  const locale = useLocale();
  const me = useMe();
  const params = useViewParams("calendar");
  const wide = useMediaQuery(BOARD_QUERY);
  const gmb = gmbParam(useGmbs());
  const tz = calendar.time_zone;
  const now = useNow(30_000);
  const today = wallOf(now, tz).date;
  const day = params.day ?? today;
  const monday = mondayOf(day);
  const mode: Mode = params.mode ?? "day";
  const [map, setMap] = useState(false);
  const [page, setPage] = useState(false);
  const [dragged, setDragged] = useState<Dragged | null>(null);
  const [picking, setPicking] = useState<Lead | null>(null);
  const [cell, setCell] = useState<Target | null>(null);
  const [version, setVersion] = useState(0);
  const changed = useCallback(() => setVersion((v) => v + 1), []);
  const mayBook = api().mayCall("post", "/leads/{brand}/{lead}/booking/assign", me.permissions);
  const { place, unschedule, dialog } = usePlace(calendar, changed);

  // The shown week, and today's next three days for the starts offered from the rail and the phone.
  const from = monday < today ? monday : today;
  const until = addDays(monday, 7) > addDays(today, 3) ? addDays(monday, 7) : addDays(today, 3);
  const days = Math.round((Date.parse(until) - Date.parse(from)) / 86_400_000);
  const appts = useResource(api(), "/calendars/{id}/appointments", { params: { path: { id: calendar.id }, query: { ...windowOf(from, days), gmb } } });
  useRereadOn(version, appts.reload);
  const { read: waitingRead, waiting } = useWaiting(calendar, version);
  const all: Appointment[] = appts.status === "ok" ? appts.data.appointments : [];
  const needs = needsOf(all, tz, now);
  const held = all.filter((a) => a.booking.status === "held").sort((a, b) => (a.booking.hold_until ?? "").localeCompare(b.booking.hold_until ?? ""));

  const lead = params.lead ?? null;
  const go = (next: { day?: string | null; mode?: Mode; settings?: boolean; lead?: [string, string] | null }) => {
    const d = next.day === undefined ? params.day : next.day;
    const m = next.mode ?? params.mode;
    const l = next.lead === undefined ? lead : next.lead;
    const s = next.settings ?? params.settings === true;
    const at = { calendar: calendar.id, ...(d == null ? {} : { day: d }), ...(m === undefined ? {} : { mode: m }), ...(s ? { settings: true } : {}), ...(l === null ? {} : { lead: l }) };
    openView({ view: "calendar", params: at }, { replace: next.settings === undefined });
  };
  const openAppt = (a: Pick<Appointment, "brand" | "lead_id">) => go({ lead: [a.brand, a.lead_id] });
  const pickCalendar = (id: number) => openView({ view: "calendar", params: { calendar: id, ...(params.day === undefined ? {} : { day: params.day }), ...(params.mode === undefined ? {} : { mode: params.mode }) } }, { replace: false });
  const shift = (n: number) => go({ day: addDays(day, mode === "day" ? n : 7 * n) });
  const goRef = useRef(go);
  const mapRef = useRef(map);
  useLayoutEffect(() => {
    goRef.current = go;
    mapRef.current = map;
  });

  useEffect(() => {
    if (!wide) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey || (e.target instanceof HTMLElement && (e.target.closest("input, textarea, select, [contenteditable], [role=dialog]") !== null))) return;
      if (e.key === "d") goRef.current({ mode: "day" });
      else if (e.key === "w") goRef.current({ mode: "week" });
      else if (e.key === "t") goRef.current({ day: null });
      else if (e.key === "m") {
        setMap(!mapRef.current);
        goRef.current({ mode: "day" });
      } else return;
      e.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [wide]);

  const top = useRef<HTMLDivElement>(null);
  const [offset, setOffset] = useState(0);
  useLayoutEffect(() => {
    if (top.current !== null) setOffset(top.current.getBoundingClientRect().top + window.scrollY);
  }, [wide, params.settings]);

  if (params.settings === true) {
    const week = new Map<number, number>();
    for (const a of all) if (a.booking.worker_id !== null) week.set(a.booking.worker_id, (week.get(a.booking.worker_id) ?? 0) + 1);
    return <CalendarSettings calendar={calendar} calendars={calendars} jobs={week} onClose={() => go({ settings: false })} />;
  }
  const appointment = lead === null ? null : (all.find((a) => a.brand === lead[0] && a.lead_id === lead[1]) ?? null);
  const onPlace = mayBook ? (d: Dragged, at: Parameters<typeof place>[1], v: Parameters<typeof place>[2]) => place(d, at, v) : null;
  const sheet = (layout: "sheet" | "page") =>
    lead !== null && (
      <AppointmentPanel
        key={lead.join("/")}
        calendar={calendar}
        leadRef={{ brand: lead[0], lead: lead[1] }}
        appointment={appointment}
        appointments={all}
        layout={layout}
        onLayout={() => setPage(layout === "sheet")}
        onClose={() => {
          setPage(false);
          go({ lead: null });
        }}
        onChanged={changed}
        onPlace={onPlace}
      />
    );
  const pickDialog = picking !== null && <PickDialog calendar={calendar} lead={picking} appointments={all} now={now} onClose={() => setPicking(null)} onPick={onPlace === null ? null : (at, v) => (setPicking(null), place({ kind: "lead", lead: picking }, at, v))} />;
  const errors = (
    <>
      {appts.status === "error" && <ErrorState failure={appts.failure} onRetry={appts.reload} />}
      {waitingRead.status === "error" && <ErrorState failure={waitingRead.failure} onRetry={waitingRead.reload} />}
    </>
  );

  if (!wide)
    return (
      <div ref={top} className="px-4">
        {errors}
        <PhoneBoard
          calendar={calendar}
          calendars={calendars}
          onCreate={onCreate}
          onCalendar={pickCalendar}
          day={day}
          appointments={all}
          waiting={waiting}
          needs={needs}
          held={held}
          now={now}
          onOpen={openAppt}
          onPick={setPicking}
          onSettings={calendar.can_edit ? () => go({ settings: true }) : null}
          onPlace={onPlace === null ? null : (l, at, v) => place({ kind: "lead", lead: l }, at, v)}
        />
        <PanelOverlay open={lead !== null} onOpenChange={(o) => !o && go({ lead: null })} title={t("cal.appointment")} desktop="sheet">
          {sheet("sheet")}
        </PanelOverlay>
        {pickDialog}
        {dialog}
      </div>
    );
  if (page && lead !== null) return sheet("page");

  const week = Array.from({ length: 7 }, (_, i) => addDays(monday, i));
  const shown = all.filter((a) => a.booking.start_at !== null && a.booking.status !== "canceled").map((a) => spanOf(a, calendar));
  const onDay = shown.filter((s) => s.date === day).map((s) => s.appt);
  const inWeek = shown.filter((s) => s.date >= monday && s.date <= (week[6] as string)).map((s) => s.appt);
  const active = calendar.workers.filter((w) => w.active);
  const on = active.filter((w) => workedOn(calendar, w.worker_id, day).length > 0);
  const offNames = active.filter((w) => !on.includes(w)).map((w) => w.name.split(" ")[0]);
  const notice = calendar.settings.notice_minutes * 60_000;
  const late = waiting.filter((l) => l.created_at !== null && now - Date.parse(l.created_at) > notice).length;
  const count = (xs: Appointment[], f: (a: Appointment) => boolean) => xs.filter(f).length;
  const collect = count(onDay, (a) => a.booking.status === "done" && a.paid_at === null);
  const dayChips = [
    [true, "neutral", t("cal.chip.jobs", { n: onDay.length, workers: on.length })],
    [count(onDay, (a) => unclosed(a, now)) > 0, "warn", t("cal.chip.unclosed", { n: count(onDay, (a) => unclosed(a, now)) })],
    [count(onDay, (a) => a.booking.status === "no_show") > 0, "error", t("cal.chip.noShow", { n: count(onDay, (a) => a.booking.status === "no_show") })],
    [count(onDay, (a) => a.booking.status === "held") > 0, "trace", t("cal.chip.held", { n: count(onDay, (a) => a.booking.status === "held") })],
    [waiting.length > 0, "warn", [t("cal.chip.waiting", { n: waiting.length }), late > 0 && t("cal.chip.late", { n: late })].filter(Boolean).join(" · ")],
    [count(onDay, (a) => a.booking.status === "done") > 0, "positive", [t("cal.chip.done", { n: count(onDay, (a) => a.booking.status === "done") }), collect > 0 && t("cal.chip.collect", { n: collect })].filter(Boolean).join(" · ")],
  ] as const;
  const weekChips = [
    [true, "neutral", t("cal.chip.week", { n: inWeek.length })],
    [count(inWeek, (a) => a.booking.status === "held") > 0, "trace", t("cal.chip.heldWeek", { n: count(inWeek, (a) => a.booking.status === "held") })],
    [waiting.length > 0, "warn", t("cal.chip.waitingWeek", { n: waiting.length })],
  ] as const;

  return (
    <div ref={top} className="flex overflow-hidden" style={{ height: `calc(100dvh - ${offset}px)` }}>
      <Rails calendar={calendar} needs={needs} waiting={waiting} held={held} now={now} dragged={dragged} onDrag={mayBook ? setDragged : null} onOpen={openAppt} onPick={setPicking} onUnschedule={unschedule} />
      <main className="flex min-w-0 flex-1 flex-col">
        <header className="flex flex-col gap-2 px-4 pt-3 pb-2">
          <div className="flex flex-wrap items-start justify-between gap-3">
            <div className="flex min-w-0 flex-col">
              <CalendarPicker calendar={calendar} calendars={calendars} onPick={pickCalendar} onCreate={onCreate} />
              <span className="truncate text-xs text-ink-soft">{t("cal.subtitle", { brand: calendar.brand, places: calendar.places.join(", "), city: tz.split("/").at(-1)?.replace(/_/g, " ") ?? tz })}</span>
            </div>
            <div className="flex flex-wrap items-center gap-2">
              <Button variant="outline" size="sm" onClick={() => go({ day: null })}>
                {t("cal.today")}
              </Button>
              <span className="flex items-center">
                <Button variant="ghost" size="sm" icon aria-label={t("cal.previous")} onClick={() => shift(-1)}>
                  <ChevronLeft aria-hidden />
                </Button>
                <Button variant="ghost" size="sm" icon aria-label={t("cal.next")} onClick={() => shift(1)}>
                  <ChevronRight aria-hidden />
                </Button>
              </span>
              <span className="min-w-28 text-base font-semibold text-ink">{mode === "day" ? dayTitle(day, locale) : rangeText(monday, week[6] as string, locale)}</span>
              <ToggleGroup type="single" variant="outline" size="sm" value={mode} onValueChange={(v) => (v === "week" || v === "day") && go({ mode: v })}>
                <ToggleGroupItem value="day">{t("cal.day")}</ToggleGroupItem>
                <ToggleGroupItem value="week">{t("cal.week")}</ToggleGroupItem>
              </ToggleGroup>
              <ToggleGroup
                type="single"
                variant="outline"
                size="sm"
                value={map && mode === "day" ? "map" : "lanes"}
                onValueChange={(v) => {
                  if (v !== "map" && v !== "lanes") return;
                  setMap(v === "map");
                  if (mode !== "day") go({ mode: "day" });
                }}
              >
                <ToggleGroupItem value="lanes">{t("cal.lanes")}</ToggleGroupItem>
                <ToggleGroupItem value="map">{t("cal.splitMap")}</ToggleGroupItem>
              </ToggleGroup>
              {calendar.can_edit && (
                <Button variant="ghost" size="sm" icon aria-label={t("cal.settings")} onClick={() => go({ settings: true })}>
                  <Settings aria-hidden />
                </Button>
              )}
            </div>
          </div>
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="flex flex-wrap gap-1.5">
              {(mode === "day" ? dayChips : weekChips).map(([shown, tone, text]) => shown && <Tag key={text} tone={tone}>{text}</Tag>)}
            </span>
            {mode === "day" && offNames.length > 0 && <span className="text-xs text-ink-soft">{t("cal.offToday", { names: offNames.join(", "), n: offNames.length })}</span>}
          </div>
          {errors}
        </header>
        <div className="flex min-h-0 flex-1 border-t border-border">
          {mode === "week" ? (
            <div className="flex min-h-0 flex-1 p-4">
              <Week calendar={calendar} week={week} appointments={all} now={now} dragged={dragged} onDrag={setDragged} onDay={(d) => go({ day: d, mode: "day" })} onPlace={onPlace === null ? null : (d, at) => onPlace(d, at, { kind: "fits" })} />
            </div>
          ) : (
            <>
              <Lanes calendar={calendar} date={day} appointments={all} now={now} selected={lead} dragged={dragged} onDrag={setDragged} onOpen={openAppt} onPlace={onPlace === null ? null : (at, v) => dragged !== null && onPlace(dragged, at, v)} onCell={onPlace === null ? null : setCell} />
              {map && <SplitMap calendar={calendar} date={day} appointments={all} waiting={waiting} now={now} onPlace={onPlace === null ? null : (l, at, v) => onPlace({ kind: "lead", lead: l }, at, v)} />}
            </>
          )}
        </div>
        <p className="border-t border-border px-4 py-1 text-right font-mono text-caption text-ink-faint">{t(mode === "day" ? (map ? "cal.hint.map" : "cal.hint.day") : "cal.hint.week")}</p>
      </main>
      <PanelOverlay open={lead !== null && !page} onOpenChange={(o) => !o && go({ lead: null })} title={t("cal.appointment")} desktop="sheet">
        {sheet("sheet")}
      </PanelOverlay>
      {pickDialog}
      {cell !== null && onPlace !== null && (
        <CellDialog
          calendar={calendar}
          at={cell}
          leads={waiting}
          appointments={all}
          now={now}
          onClose={() => setCell(null)}
          onPick={(l) => {
            setCell(null);
            onPlace({ kind: "lead", lead: l }, cell, verdictOf(calendar, all, l, cell, now));
          }}
        />
      )}
      {dialog}
    </div>
  );
}

/** An empty spot clicked: the calendar's leads without a slot, found by name or phone, each judged at that start. */
function CellDialog({ calendar, at, leads, appointments, now, onClose, onPick }: { calendar: Calendar; at: Target; leads: Lead[]; appointments: readonly Appointment[]; now: number; onClose: () => void; onPick: (l: Lead) => void }) {
  const t = useT();
  const locale = useLocale();
  const [query, setQuery] = useState("");
  const worker = calendar.workers.find((w) => w.worker_id === at.worker)?.name ?? String(at.worker);
  const shown = leads.filter((l) => matches(l, query));
  return (
    <PanelOverlay open onOpenChange={(o) => !o && onClose()} title={t("cal.cell.title", { worker, when: `${dayTitle(at.date, locale)} · ${hhmm(at.minutes)}` })} desktop="dialog">
      <div className="flex flex-col gap-2">
        <Input autoFocus value={query} onChange={(e) => setQuery(e.target.value)} placeholder={t("cal.cell.search")} aria-label={t("cal.cell.search")} />
        {shown.length === 0 && <p className="p-2 text-sm text-ink-soft">{t("cal.cell.none")}</p>}
        <ul className="flex max-h-96 flex-col gap-1 overflow-y-auto">
          {shown.map((l) => {
            const c = contactOf(l.pii);
            const v = verdictOf(calendar, appointments, l, at, now);
            return (
              <li key={`${l.brand}/${l.lead_id}`}>
                <button type="button" disabled={v.kind === "busy" || v.kind === "skipped"} onClick={() => onPick(l)} className="flex w-full items-center gap-2 rounded-md p-2 text-left text-sm hover:bg-hover disabled:opacity-50">
                  <span className="flex min-w-0 flex-1 flex-col">
                    <span className="truncate text-ink">{c.name ?? c.phone ?? l.lead_id}</span>
                    <span className="truncate text-xs text-ink-soft">{[c.need, l.postal_code, l.location].filter(Boolean).join(" · ")}</span>
                  </span>
                  <span className={cn("flex-none text-xs", v.kind === "fits" ? "text-positive-ink" : v.kind === "ask" ? "text-accent-warn" : "text-accent-error")}>
                    {v.kind === "fits" ? t("cal.ghost.fits") : v.kind === "ask" ? t(`cal.ghost.${v.asks[0]?.kind ?? "hours"}`) : t("cal.sheet.busy")}
                  </span>
                </button>
              </li>
            );
          })}
        </ul>
      </div>
    </PanelOverlay>
  );
}

/** A waiting lead's starts (Figma P2), from a click on its card or its Assign. */
function PickDialog({ calendar, lead, appointments, now, onClose, onPick }: { calendar: Calendar; lead: Lead; appointments: readonly Appointment[]; now: number; onClose: () => void; onPick: Parameters<typeof StartsPicker>[0]["onPick"] | null }) {
  const c = contactOf(lead.pii);
  const wish = useWish(lead.booking, calendar.time_zone);
  return (
    <PanelOverlay open onOpenChange={(o) => !o && onClose()} title={c.name ?? c.phone ?? lead.lead_id} description={[c.need, lead.postal_code, wish].filter(Boolean).join(" · ")} desktop="dialog">
      {onPick !== null && <StartsPicker calendar={calendar} appointments={appointments} placing={lead} now={now} onPick={onPick} />}
    </PanelOverlay>
  );
}
