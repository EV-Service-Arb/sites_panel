import { cn } from "@evinvest/uikit";
import { useEffect, useRef, useState } from "react";

import { type Appointment, type Calendar, workerColor } from "@/entities/calendar";
import { type Lead, contactOf } from "@/entities/lead";
import { useT } from "@/shared/i18n";

import { spanOf } from "../model/board";
import type { Target, Verdict } from "../model/rules";
import { useWish, waitText } from "./parts";
import { StartsPicker } from "./starts-picker";

type LatLon = readonly [number, number];

/** shortcut: the postal codes placed are France's, so the map draws only a calendar on Paris' clock; a calendar elsewhere needs its country's table. */
const PLACED_ZONES = new Set(["Europe/Paris"]);

let table: Promise<Map<string, LatLon>> | null = null;
const loadTable = () =>
  (table ??= import("../config/postal-fr").then(({ POSTAL_FR }) => new Map(POSTAL_FR.split(";").map((e) => {
    const [lat, lon] = e.slice(5).split(",").map(Number);
    if (lat === undefined || lon === undefined) throw new Error(`${e}: a postal entry without its point`);
    return [e.slice(0, 5), [lat, lon] as const];
  }))));

const TILE = 256;
const worldX = (lon: number, z: number) => ((lon + 180) / 360) * TILE * 2 ** z;
const worldY = (lat: number, z: number) => {
  const r = (lat * Math.PI) / 180;
  return ((1 - Math.log(Math.tan(r) + 1 / Math.cos(r)) / Math.PI) / 2) * TILE * 2 ** z;
};

export interface SplitMapProps {
  calendar: Calendar;
  date: string;
  appointments: readonly Appointment[];
  waiting: Lead[];
  now: number;
  /** Null: the caller may not book. */
  onPlace: ((lead: Lead, at: Target, verdict: Verdict) => void) | null;
}

/**
 * The day on a map (Figma D3): each worker's jobs where their postal codes are, in order, driven solid and still to
 * drive dashed; the waiting leads beside them, one opened with its starts. OSM's tiles; a postal code's point is its
 * communes' mean, so jobs of one code share it.
 */
export function SplitMap({ calendar, date, appointments, waiting, now, onPlace }: SplitMapProps) {
  const t = useT();
  const box = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState<[number, number] | null>(null);
  const [points, setPoints] = useState<Map<string, LatLon> | null>(null);
  const [open, setOpen] = useState<string | null>(null);
  const placed = PLACED_ZONES.has(calendar.time_zone);
  useEffect(() => {
    if (placed) void loadTable().then(setPoints);
  }, [placed]);
  useEffect(() => {
    const el = box.current;
    if (el === null) return;
    const ro = new ResizeObserver(([e]) => e && setSize([e.contentRect.width, e.contentRect.height]));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const day = appointments
    .filter((a) => a.booking.start_at !== null && a.booking.worker_id !== null && a.booking.status !== "canceled")
    .map((a) => spanOf(a, calendar))
    .filter((s) => s.date === date)
    .sort((a, b) => a.from - b.from);
  const at = (code: string | null) => (code === null || points === null ? null : (points.get(code) ?? null));
  const jobs = day.flatMap((s) => {
    const p = at(s.appt.postal_code);
    return p === null ? [] : [{ s, p }];
  });
  const leads = waiting.flatMap((l) => {
    const p = at(l.postal_code);
    return p === null ? [] : [{ l, p }];
  });
  const unplaced = day.length - jobs.length + waiting.length - leads.length;
  const all = [...jobs.map((j) => j.p), ...leads.map((l) => l.p)];
  const opened = waiting.find((l) => `${l.brand}/${l.lead_id}` === open) ?? null;

  let view: { z: number; ox: number; oy: number } | null = null;
  if (size !== null && all.length > 0) {
    const [w, h] = size;
    const pad = 70;
    let z = 15;
    for (; z > 5; z--) {
      const xs = all.map(([, lon]) => worldX(lon, z));
      const ys = all.map(([lat]) => worldY(lat, z));
      if (Math.max(...xs) - Math.min(...xs) <= w - 2 * pad && Math.max(...ys) - Math.min(...ys) <= h - 2 * pad) break;
    }
    const xs = all.map(([, lon]) => worldX(lon, z));
    const ys = all.map(([lat]) => worldY(lat, z));
    view = { z, ox: (Math.min(...xs) + Math.max(...xs)) / 2 - w / 2, oy: (Math.min(...ys) + Math.max(...ys)) / 2 - h / 2 };
  }
  const xy = ([lat, lon]: LatLon, k = 0): [number, number] => {
    if (view === null) throw new Error("a point drawn before the view");
    const spread = k === 0 ? [0, 0] : [Math.cos(k * 2.4) * 9 * Math.sqrt(k), Math.sin(k * 2.4) * 9 * Math.sqrt(k)];
    return [worldX(lon, view.z) - view.ox + (spread[0] ?? 0), worldY(lat, view.z) - view.oy + (spread[1] ?? 0)];
  };
  const seen = new Map<string, number>();
  const nth = (p: LatLon) => {
    const key = p.join();
    const k = seen.get(key) ?? 0;
    seen.set(key, k + 1);
    return k;
  };
  const pins = jobs.map((j) => ({ ...j, at: xy(j.p, nth(j.p)) }));
  const waitPins = leads.map((l) => ({ ...l, at: xy(l.p, nth(l.p)) }));
  const workers = calendar.workers.filter((w) => w.active && day.some((s) => s.appt.booking.worker_id === w.worker_id));

  return (
    <div ref={box} className="relative min-h-80 flex-1 overflow-hidden bg-muted">
      {view !== null && size !== null && (
        <>
          <Tiles z={view.z} ox={view.ox} oy={view.oy} w={size[0]} h={size[1]} />
          <svg className="absolute inset-0" width={size[0]} height={size[1]} aria-hidden>
            {workers.map((w) => {
              const mine = pins.filter((p) => p.s.appt.booking.worker_id === w.worker_id);
              const color = workerColor(calendar.workers, w.worker_id);
              return mine.slice(1).map((p, i) => {
                const prev = mine[i];
                if (prev === undefined) throw new Error("a pin's previous is the one before it");
                const driven = Date.parse(p.s.appt.booking.start_at as string) <= now;
                return <line key={p.s.appt.lead_id} x1={prev.at[0]} y1={prev.at[1]} x2={p.at[0]} y2={p.at[1]} stroke={color} strokeWidth={2} strokeDasharray={driven ? undefined : "6 5"} opacity={0.85} />;
              });
            })}
          </svg>
          {pins.map((p) => {
            const w = p.s.appt.booking.worker_id as number;
            const n = pins.filter((q) => q.s.appt.booking.worker_id === w).indexOf(p) + 1;
            const done = p.s.appt.booking.status === "done" || p.s.appt.booking.status === "no_show";
            const c = contactOf(p.s.appt.pii);
            return (
              <span
                key={p.s.appt.lead_id}
                title={`${n} · ${c.name ?? p.s.appt.lead_id} · ${p.s.appt.postal_code}`}
                className={cn("absolute flex size-5 -translate-x-1/2 -translate-y-1/2 items-center justify-center rounded-full border-2 border-background text-caption font-semibold text-background", done && "opacity-60")}
                style={{ left: p.at[0], top: p.at[1], background: workerColor(calendar.workers, w) }}
              >
                {n}
              </span>
            );
          })}
          {waitPins.map(({ l, at: [x, y] }) => {
            const key = `${l.brand}/${l.lead_id}`;
            return (
              <button
                key={key}
                type="button"
                aria-label={contactOf(l.pii).name ?? l.lead_id}
                onClick={() => setOpen(open === key ? null : key)}
                className={cn("absolute flex size-6 -translate-x-1/2 -translate-y-1/2 items-center justify-center rounded-full border-2 border-dashed border-accent-warn bg-background/80 text-xs font-bold text-accent-warn", open === key && "ring-2 ring-accent-warn")}
                style={{ left: x, top: y }}
              >
                !
              </button>
            );
          })}
        </>
      )}
      <div className="absolute top-3 left-3 flex flex-col gap-1 rounded-md border border-border bg-popover/95 px-3 py-2 text-xs text-ink-mid">
        {workers.map((w) => (
          <span key={w.worker_id} className="flex items-center gap-2">
            <span aria-hidden className="size-2 rounded-full" style={{ background: workerColor(calendar.workers, w.worker_id) }} />
            {w.name}
          </span>
        ))}
        <span className="flex items-center gap-2">
          <span aria-hidden className="size-2 rounded-full border border-dashed border-accent-warn" />
          {t("cal.map.waiting")}
        </span>
        <span className="max-w-48 text-caption text-ink-faint">{t("cal.map.legend")}</span>
        {unplaced > 0 && <span className="max-w-48 text-caption text-ink-faint">{t("cal.map.unplaced", { n: unplaced })}</span>}
      </div>
      {!placed && <p className="absolute inset-0 flex items-center justify-center p-6 text-center text-sm text-ink-soft">{t("cal.map.noTable")}</p>}
      {placed && points !== null && all.length === 0 && <p className="absolute inset-0 flex items-center justify-center p-6 text-center text-sm text-ink-soft">{t("cal.map.empty")}</p>}
      {opened !== null && <LeadCardOnMap calendar={calendar} lead={opened} date={date} appointments={appointments} now={now} onPlace={onPlace} />}
      <span className="absolute right-1 bottom-0.5 text-caption text-ink-faint">
        © <a className="underline" href="https://www.openstreetmap.org/copyright" target="_blank" rel="noreferrer">OpenStreetMap</a> · GeoNames
      </span>
    </div>
  );
}

function Tiles({ z, ox, oy, w, h }: { z: number; ox: number; oy: number; w: number; h: number }) {
  const n = 2 ** z;
  const tiles: [number, number][] = [];
  for (let tx = Math.floor(ox / TILE); tx <= Math.floor((ox + w) / TILE); tx++) for (let ty = Math.floor(oy / TILE); ty <= Math.floor((oy + h) / TILE); ty++) if (ty >= 0 && ty < n) tiles.push([tx, ty]);
  return (
    <div aria-hidden className="absolute inset-0 [filter:invert(1)_hue-rotate(180deg)_brightness(0.85)_contrast(0.9)_saturate(0.3)]">
      {tiles.map(([tx, ty]) => (
        <img key={`${tx}/${ty}`} alt="" draggable={false} className="absolute max-w-none select-none" width={TILE} height={TILE} style={{ left: tx * TILE - ox, top: ty * TILE - oy }} src={`https://tile.openstreetmap.org/${z}/${((tx % n) + n) % n}/${ty}.png`} />
      ))}
    </div>
  );
}

function LeadCardOnMap({ calendar, lead, date, appointments, now, onPlace }: { calendar: Calendar; lead: Lead; date: string; appointments: readonly Appointment[]; now: number; onPlace: SplitMapProps["onPlace"] }) {
  const t = useT();
  const c = contactOf(lead.pii);
  const wish = useWish(lead.booking, calendar.time_zone);
  return (
    <div className="absolute top-3 right-3 flex max-h-[calc(100%-1.5rem)] w-80 flex-col gap-2 overflow-y-auto rounded-lg border border-border bg-popover p-3 shadow-lg">
      <span className="flex items-center justify-between gap-2">
        <span className="truncate font-medium text-ink">{c.name ?? c.phone ?? lead.lead_id}</span>
        {lead.created_at !== null && <span className="rounded-sm border border-tint-warn-edge px-1.5 text-xs text-accent-warn">{t("cal.map.waitingFor", { wait: waitText(now - Date.parse(lead.created_at)) })}</span>}
      </span>
      <span className="text-xs text-ink-soft">{[c.need, lead.postal_code, wish, lead.location].filter(Boolean).join(" · ")}</span>
      {onPlace !== null && <StartsPicker calendar={calendar} appointments={appointments} placing={lead} now={now} only={date} onPick={(at, v) => onPlace(lead, at, v)} />}
    </div>
  );
}
