import { Button, DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuLabel, DropdownMenuSeparator, DropdownMenuTrigger } from "@evinvest/uikit";
import { CalendarDays, Check, ChevronDown, Plus } from "lucide-react";

import type { Calendar } from "@/entities/calendar";
import { usePlaces } from "@/entities/place";
import { useT } from "@/shared/i18n";

/** "Plumbing · Lyon ▾": every calendar of the selection, the places in none, a new one. */
export function CalendarPicker({ calendar, calendars, onPick, onCreate }: { calendar: Calendar; calendars: Calendar[]; onPick: (id: number) => void; onCreate: (() => void) | null }) {
  const t = useT();
  const places = usePlaces();
  const inOne = new Set(calendars.flatMap((c) => c.places.map((p) => `${c.brand}/${p}`)));
  const loose = places.filter((p) => !inOne.has(`${p.brand}/${p.location}`)).length;
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button variant="outline" size="sm">
          <CalendarDays aria-hidden />
          {calendar.name}
          <span className="font-mono text-xs text-ink-soft">{t("cal.places.count", { n: calendar.places.length })}</span>
          <ChevronDown aria-hidden />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-80">
        <DropdownMenuLabel className="font-mono text-xs uppercase">{t("cal.picker.title", { n: calendars.length })}</DropdownMenuLabel>
        {calendars.map((c) => (
          <DropdownMenuItem key={c.id} onSelect={() => onPick(c.id)} className="flex items-start gap-2">
            <CalendarDays aria-hidden className="mt-0.5 size-4" />
            <span className="flex min-w-0 flex-1 flex-col">
              <span className="text-ink">{c.name}</span>
              <span className="flex justify-between gap-2 text-xs text-ink-soft">
                <span>{t("cal.picker.line", { brand: c.brand, places: c.places.length, workers: c.workers.filter((w) => w.active).length })}</span>
                <span className="font-mono">{c.time_zone}</span>
              </span>
            </span>
            {c.id === calendar.id && <Check aria-hidden className="size-4" />}
          </DropdownMenuItem>
        ))}
        <DropdownMenuSeparator />
        {loose > 0 && <DropdownMenuLabel className="text-xs font-normal text-ink-soft">{t("cal.picker.loose", { n: loose })}</DropdownMenuLabel>}
        {onCreate && (
          <DropdownMenuItem onSelect={onCreate}>
            <Plus aria-hidden />
            {t("cal.new")}
          </DropdownMenuItem>
        )}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
