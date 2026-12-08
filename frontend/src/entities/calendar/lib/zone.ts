import { DAYS, type DayOfWeek, startAtOf } from "@evinvest/sites-contract";

/** A moment on a calendar's wall clock: its local day and the minute since that day's midnight. */
export interface Wall {
  date: string;
  minutes: number;
}

const DAY_MS = 86_400_000;
const formats = new Map<string, Intl.DateTimeFormat>();

function formatOf(tz: string): Intl.DateTimeFormat {
  let f = formats.get(tz);
  if (f === undefined) {
    f = new Intl.DateTimeFormat("en-US", { timeZone: tz, year: "numeric", month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit", hourCycle: "h23" });
    formats.set(tz, f);
  }
  return f;
}

export function wallOf(at: string | number, tz: string): Wall {
  const parts = formatOf(tz).formatToParts(new Date(at));
  const part = (type: Intl.DateTimeFormatPartTypes) => {
    const p = parts.find((x) => x.type === type);
    if (p === undefined) throw new Error(`no ${type} in ${tz}'s reading of ${String(at)}`);
    return p.value;
  };
  return { date: `${part("year")}-${part("month")}-${part("day")}`, minutes: Number(part("hour")) * 60 + Number(part("minute")) };
}

function utcOf(date: string): number {
  const ms = Date.parse(`${date}T00:00:00Z`);
  if (Number.isNaN(ms)) throw new Error(`${date} is not a day`);
  return ms;
}

const mondayOffset = (date: string) => (new Date(utcOf(date)).getUTCDay() + 6) % 7;

export const addDays = (date: string, n: number): string => new Date(utcOf(date) + n * DAY_MS).toISOString().slice(0, 10);

export function weekdayOf(date: string): DayOfWeek {
  const day = DAYS[mondayOffset(date)];
  if (day === undefined) throw new Error("DAYS lists seven days");
  return day;
}

export const mondayOf = (date: string): string => addDays(date, -mondayOffset(date));

export const hhmm = (minutes: number): string => `${String(Math.floor(minutes / 60)).padStart(2, "0")}:${String(minutes % 60).padStart(2, "0")}`;

/** The instant of a wall-clock minute on a local day; null for a time the clocks skip. */
export const instantAt = (tz: string, date: string, minutes: number): string | null => startAtOf(tz, date, hhmm(minutes));

/** Instants spanning `days` local days from `date` in any zone (offsets reach ±14 h): what is read, then kept by its local day. */
export function windowOf(date: string, days: number): { from: string; to: string } {
  const margin = 14 * 3_600_000;
  return { from: new Date(utcOf(date) - margin).toISOString(), to: new Date(utcOf(date) + days * DAY_MS + margin).toISOString() };
}

const utcDate = (date: string) => new Date(utcOf(date));

/** "Mon 8". */
export const dayHead = (date: string, locale: string): string => {
  const d = utcDate(date);
  return `${d.toLocaleDateString(locale, { weekday: "short", timeZone: "UTC" })} ${d.getUTCDate()}`;
};

/** "Tue 9 Dec". */
export const dayTitle = (date: string, locale: string): string => utcDate(date).toLocaleDateString(locale, { weekday: "short", day: "numeric", month: "short", timeZone: "UTC" });

/** "Dec 8 – 14". */
export const rangeText = (first: string, last: string, locale: string): string =>
  new Intl.DateTimeFormat(locale, { month: "short", day: "numeric", timeZone: "UTC" }).formatRange(utcDate(first), utcDate(last));
