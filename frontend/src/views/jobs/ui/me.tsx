import { useResource } from "@evinvest/api/react";
import { Badge, Button, Settled, Skeleton } from "@evinvest/uikit";
import { ArrowRight, CalendarOff, Clock, Euro, MapPin, TriangleAlert, User } from "lucide-react";
import { useState } from "react";

import { dayTitle, wallOf } from "@/entities/calendar";
import { formatHours } from "@/entities/place";
import { api } from "@/shared/api";
import type { JobsMe, OwnCalendar } from "@/shared/api/schema";
import { useLocale, useT } from "@/shared/i18n";
import { formatDay, formatMoney, formatPercent } from "@/shared/lib/format";
import { useNow } from "@/shared/lib/use-now";
import { ErrorState } from "@/shared/ui/error-state";
import { ScreenFrame } from "@/shared/ui/screen-frame";

import { TabBarRoom } from "./open-job";
import { Line, SectionTitle } from "./parts";
import { JobsTabs } from "./tabs";

// The host's own page: its account, language and sign-out.
const ACCOUNT_HREF = "/user/account";

/** Who the worker is (Figma N2): each calendar's hours, coverage and share, and their own record there. */
export function MeScreen() {
  const t = useT();
  const me = useResource(api(), "/jobs/me", {});
  if (me.status !== "ok")
    return (
      <ScreenFrame title={t("jobs.me.title")} actions={<JobsTabs at="me" />}>
        <Settled loading={me.status === "loading"} skeleton={<Skeleton className="h-64 w-full" />}>
          {me.status === "error" && <ErrorState failure={me.failure} onRetry={me.reload} />}
        </Settled>
      </ScreenFrame>
    );
  return <Me me={me.data} />;
}

function Me({ me }: { me: JobsMe }) {
  const t = useT();
  const locale = useLocale();
  const [picked, setPicked] = useState(0);
  const w = me.worker;
  const shown = me.calendars[picked];
  return (
    <ScreenFrame title={w?.name ?? t("jobs.me.title")} description={w ? [w.email, w.phone].filter(Boolean).join(" · ") : t("jobs.noWorker")} actions={<JobsTabs at="me" />}>
      <div className="mx-auto flex w-full max-w-md flex-col gap-4">
        {w && (
          <>
            <SectionTitle end={me.calendars.length}>{t("jobs.me.calendars")}</SectionTitle>
            {me.calendars.length === 0 && <p className="text-sm text-ink-soft">{t("jobs.me.noCalendar")}</p>}
            {me.calendars.map((c) => (
              <CalendarCard key={c.calendar_id} c={c} />
            ))}
          </>
        )}
        {shown && (
          <>
            <SectionTitle end={t("jobs.me.since", { day: formatDay(shown.counted_from.slice(0, 10), locale) })}>{t("jobs.me.record")}</SectionTitle>
            {me.calendars.length > 1 && (
              <div className="flex gap-1 overflow-x-auto">
                {me.calendars.map((c, i) => (
                  <Button key={c.calendar_id} size="sm" variant={i === picked ? "primary" : "ghost"} onClick={() => setPicked(i)}>
                    {c.name}
                  </Button>
                ))}
              </div>
            )}
            <Record c={shown} />
            <p className="text-xs text-ink-faint">{t("jobs.me.record.why")}</p>
          </>
        )}
        <a href={ACCOUNT_HREF} className="flex items-center gap-3 rounded-lg border border-border px-3.5 py-3 text-sm text-ink hover:bg-hover">
          <User aria-hidden className="size-4 text-ink-soft" />
          <span className="flex-1">{t("jobs.me.account")}</span>
          <ArrowRight aria-hidden className="size-4 text-ink-soft" />
        </a>
      </div>
      <TabBarRoom />
    </ScreenFrame>
  );
}

function CalendarCard({ c }: { c: OwnCalendar }) {
  const t = useT();
  const locale = useLocale();
  const now = useNow(60_000);
  const ahead = c.time_off.filter((o) => Date.parse(o.to) > now);
  const day = (at: string) => dayTitle(wallOf(at, c.time_zone).date, locale);
  return (
    <section className="flex flex-col gap-2.5 rounded-xl border border-border p-4">
      <div className="flex items-center justify-between gap-2">
        <h3 className="font-semibold text-ink">{c.name}</h3>
        <Badge tone={c.active ? "positive" : "neutral"}>{t(c.active ? "jobs.me.active" : "jobs.me.paused")}</Badge>
      </div>
      <Line icon={<Clock aria-hidden />}>{c.hours.length === 0 ? t("jobs.me.noHours") : formatHours(c.hours, t)}</Line>
      <Line icon={<MapPin aria-hidden />}>{c.coverage === "all" ? t("jobs.me.coversAll") : c.coverage.length === 0 ? t("jobs.me.coversNone") : t("jobs.me.covers", { codes: c.coverage.join(" · ") })}</Line>
      {c.commission_bp === null ? (
        <Line icon={<TriangleAlert aria-hidden />} className="text-accent-warn">
          {t("jobs.me.shareUnsaid")}
        </Line>
      ) : (
        <Line icon={<Euro aria-hidden />}>{t("jobs.me.share", { pct: formatPercent(c.commission_bp / 100, locale) })}</Line>
      )}
      {ahead.map((o) => (
        <Line key={o.from} icon={<CalendarOff aria-hidden />} className="text-ink-soft">
          {t("jobs.me.off", { from: day(o.from), to: day(o.to) })}
        </Line>
      ))}
    </section>
  );
}

function Record({ c }: { c: OwnCalendar }) {
  const t = useT();
  const locale = useLocale();
  const r = c.record;
  const money = (minor: number) => formatMoney(minor, c.currency, locale);
  const of = (n: number) => t("share.nOf", { n, of: r.assignments });
  const tiles: [string, string, string][] = [
    [t("jobs.me.given"), String(r.assignments), t("jobs.me.open", { n: r.open })],
    [t("jobs.me.done"), String(r.done), of(r.done)],
    [t("jobs.me.noShow"), String(r.no_show), of(r.no_show)],
    [t("jobs.me.doneUnpaid"), String(r.done_unpaid), t("jobs.me.paid", { n: r.paid })],
    [t("jobs.me.collected"), money(r.billed), t("jobs.me.collected.sub")],
    [t("jobs.me.commission"), money(r.commission), c.commission_bp === null ? "–" : t("jobs.me.share.short", { pct: formatPercent(c.commission_bp / 100, locale) })],
  ];
  return (
    <div className="grid grid-cols-2 gap-2">
      {tiles.map(([label, value, sub]) => (
        <div key={label} className="flex flex-col gap-0.5 rounded-lg border border-border p-3">
          <span className="text-xs text-ink-soft">{label}</span>
          <span className="font-mono text-xl font-semibold text-ink">{value}</span>
          <span className="text-xs text-ink-faint">{sub}</span>
        </div>
      ))}
    </div>
  );
}
