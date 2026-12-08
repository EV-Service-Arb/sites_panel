import { cn } from "@evinvest/uikit";
import { type ReactNode, useRef, useState } from "react";

import { type Appointment, type Calendar, hhmm } from "@/entities/calendar";

import type { Placed, Span } from "../model/board";
import { AppointmentBlock } from "./appointment-block";

/** One column of the grid: a day of the week, or a worker's lane of one day. */
export interface Column {
  key: string;
  date: string;
  head: ReactNode;
  /** The lane's worker; null for a day of the week, or the lane of slots given to nobody. */
  workerId: number | null;
  /** Shaded: nobody (or the lane's worker) works then. */
  off: Span[];
  items: Placed[];
}

/** Where a click or a drop landed: a local day, a minute on the calendar's step, the lane's worker. */
export interface Cell {
  date: string;
  minutes: number;
  workerId: number | null;
}

const HOUR_PX = 56;
const px = (minutes: number) => (minutes / 60) * HOUR_PX;

export interface TimeGridProps {
  calendar: Calendar;
  columns: Column[];
  hours: Span;
  /** The column holding "now", and its minute. */
  now: { date: string; minutes: number };
  selected: [string, string] | null;
  onOpen: (a: Appointment) => void;
  /** Null: the caller may not book. */
  onBook: ((cell: Cell) => void) | null;
  onDrop: ((a: Appointment, cell: Cell) => void) | null;
  /** What the hover over an empty cell says. */
  ghost: (cell: Cell) => string;
}

/** Hours down, columns across; appointments where they fall, the hours nobody works shaded, a line at now. */
export function TimeGrid({ calendar, columns, hours, now, selected, onOpen, onBook, onDrop, ghost: label }: TimeGridProps) {
  const [lo, hi] = hours;
  const step = calendar.settings.step_minutes;
  const [ghost, setGhost] = useState<{ key: string; minutes: number } | null>(null);
  const dragged = useRef<Appointment | null>(null);
  const rows = Array.from({ length: (hi - lo) / 60 }, (_, i) => lo + i * 60);
  const height = px(hi - lo);
  const cellAt = (e: React.MouseEvent<HTMLElement>, col: Column): Cell => {
    const y = e.clientY - e.currentTarget.getBoundingClientRect().top;
    const minute = lo + Math.floor(((y / HOUR_PX) * 60) / step) * step;
    return { date: col.date, minutes: Math.min(Math.max(minute, lo), hi - step), workerId: col.workerId };
  };
  const onBlock = (e: React.MouseEvent) => e.target instanceof Element && e.target.closest("[data-block]") !== null;

  return (
    <div className="overflow-x-auto rounded-lg border border-border">
      <div className="grid" style={{ gridTemplateColumns: `3.5rem repeat(${columns.length}, minmax(7rem, 1fr))` }}>
        <div className="sticky left-0 z-10 border-b border-border bg-background" />
        {columns.map((col) => (
          <div key={col.key} className={cn("border-b border-l border-border px-2 py-1.5 text-sm", col.date === now.date && columns.every((c) => c.workerId === null) && "bg-hover")}>
            {col.head}
          </div>
        ))}
        <div className="sticky left-0 z-10 bg-background" style={{ height }}>
          {rows.map((m) => (
            <span key={m} className="absolute right-1.5 font-mono text-xs text-ink-soft" style={{ top: px(m - lo) + 2 }}>
              {hhmm(m)}
            </span>
          ))}
          {now.minutes >= lo && now.minutes < hi && columns.some((c) => c.date === now.date) && (
            <span className="absolute right-0.5 z-20 -translate-y-1/2 rounded-sm bg-accent-error px-1 font-mono text-xs text-on-accent-error" style={{ top: px(now.minutes - lo) }}>
              {hhmm(now.minutes)}
            </span>
          )}
        </div>
        {columns.map((col) => (
          <div
            key={col.key}
            role="presentation"
            className={cn("relative border-l border-border", onBook && "cursor-pointer")}
            style={{ height }}
            onMouseMove={(e) => {
              const minutes = onBook && !onBlock(e) ? cellAt(e, col).minutes : null;
              setGhost((g) => (minutes === null ? null : g?.key === col.key && g.minutes === minutes ? g : { key: col.key, minutes }));
            }}
            onMouseLeave={() => setGhost(null)}
            onClick={(e) => onBook && !onBlock(e) && onBook(cellAt(e, col))}
            onDragOver={(e) => onDrop && dragged.current && e.preventDefault()}
            onDrop={(e) => {
              e.preventDefault();
              const a = dragged.current;
              dragged.current = null;
              if (onDrop && a) onDrop(a, cellAt(e, col));
            }}
          >
            {rows.map((m) => (
              <div key={m} className="absolute inset-x-0 border-t border-border-subtle" style={{ top: px(m - lo) }} />
            ))}
            {col.off.map(([from, to]) => (
              <div key={from} aria-hidden className="absolute inset-x-0 bg-muted" style={{ top: px(Math.max(from, lo) - lo), height: px(Math.min(to, hi) - Math.max(from, lo)) }} />
            ))}
            {col.items.map((p) => (
              <AppointmentBlock
                key={`${p.appt.brand}/${p.appt.lead_id}`}
                placed={p}
                calendar={calendar}
                style={{ top: px(p.from - lo), height: Math.max(px(p.to - p.from) - 2, 20), left: `calc(${(p.col / p.cols) * 100}% + 2px)`, width: `calc(${100 / p.cols}% - 4px)` }}
                selected={selected !== null && selected[0] === p.appt.brand && selected[1] === p.appt.lead_id}
                onOpen={() => onOpen(p.appt)}
                onDragStart={onDrop ? () => (dragged.current = p.appt) : null}
              />
            ))}
            {ghost?.key === col.key && (
              <div
                aria-hidden
                className="pointer-events-none absolute inset-x-0.5 z-10 rounded-md border border-dashed border-primary-border bg-tint-primary-wash px-1.5 py-0.5 text-xs text-ink"
                style={{ top: px(ghost.minutes - lo), height: px(Math.min(calendar.settings.duration_minutes, hi - ghost.minutes)) }}
              >
                {label({ date: col.date, minutes: ghost.minutes, workerId: col.workerId })}
              </div>
            )}
            {col.date === now.date && now.minutes >= lo && now.minutes < hi && (
              <div aria-hidden className="pointer-events-none absolute inset-x-0 z-20 h-0.5 bg-accent-error" style={{ top: px(now.minutes - lo) }} />
            )}
          </div>
        ))}
      </div>
    </div>
  );
}
