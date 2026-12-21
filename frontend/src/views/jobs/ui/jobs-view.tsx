import { useResource } from "@evinvest/api/react";
import { Badge, Button, Count, Settled, Skeleton } from "@evinvest/uikit";
import { ArrowRight, MapPin } from "lucide-react";
import { useState } from "react";

import { addDays, dayTitle, initials, wallOf, windowOf } from "@/entities/calendar";
import { api } from "@/shared/api";
import { useLocale, useT } from "@/shared/i18n";
import { formatWait } from "@/shared/lib/format";
import { dayOfDate } from "@/shared/lib/instant";
import { useNow } from "@/shared/lib/use-now";
import { EmptyState } from "@/shared/ui/empty-state";
import { ErrorState } from "@/shared/ui/error-state";
import { ScreenFrame } from "@/shared/ui/screen-frame";

import { type Slotted, customerOf, depositOf, isClosed, keyOf, slotted, span, stageOf, textOf } from "../model/job";
import { AbsentScreen } from "./absent";
import { OnMyWay } from "./eta";
import { FinishScreen } from "./finish";
import { JobScreen } from "./job-screen";
import { CallLink, JobRow, Line, MoneyLine, NavigateLink, SectionTitle, StageBadge, useMoney } from "./parts";

type Open = { key: string; at: "job" | "finish" | "absent" };

const OPEN_STAGES = new Set(["booked", "on_the_way", "on_site"]);

/** A worker's own jobs (Figma Jobs J1–J6): today with the next one up top, then one job through its course. */
export function JobsView() {
  const t = useT();
  const locale = useLocale();
  const now = useNow(30_000);
  const money = useMoney();
  // Fixed when the screen opens (one moving with the clock would re-read on every tick); wide enough that any zone's today and tomorrow are in it.
  const [range] = useState(() => windowOf(addDays(dayOfDate(new Date()), -1), 4));
  const jobs = useResource(api(), "/jobs", { params: { query: range } });
  const [open, setOpen] = useState<Open | null>(null);

  if (jobs.status !== "ok")
    return (
      <ScreenFrame title={t("jobs.title")}>
        <Settled loading={jobs.status === "loading"} skeleton={<Skeleton className="h-64 w-full" />}>
          {jobs.status === "error" && <ErrorState failure={jobs.failure} onRetry={jobs.reload} />}
        </Settled>
      </ScreenFrame>
    );

  const worker = jobs.data.worker;
  const list = jobs.data.jobs.map(slotted).sort((a, b) => a.start.localeCompare(b.start));
  const todayOf = (j: Slotted) => wallOf(now, j.tz).date;
  const todays = list.filter((j) => j.day === todayOf(j));
  const tomorrows = list.filter((j) => j.day === addDays(todayOf(j), 1));
  // The header's days: the clock of the jobs' calendar, or the phone's while there is none.
  const today = wallOf(now, list[0]?.tz ?? Intl.DateTimeFormat().resolvedOptions().timeZone).date;
  const openOnes = todays.filter((j) => OPEN_STAGES.has(stageOf(j)));
  const next = openOnes[0] ?? null;
  const later = todays.filter((j) => j !== next && !isClosed(stageOf(j)));
  const closed = todays.filter((j) => isClosed(stageOf(j)));
  const shown = open && list.find((j) => keyOf(j) === open.key);
  const go = (j: Slotted, at: Open["at"] = "job") => setOpen({ key: keyOf(j), at });

  if (shown && open) {
    if (worker === null) throw new Error("jobs without a worker");
    const back = () => go(shown);
    const closedNow = () => {
      jobs.reload();
      back();
    };
    if (open.at === "finish") return <FinishScreen job={shown} onBack={back} onPhotos={jobs.reload} onClosed={closedNow} />;
    if (open.at === "absent") return <AbsentScreen job={shown} now={now} onBack={back} onPhotos={jobs.reload} onClosed={closedNow} />;
    return (
      <JobScreen
        job={shown}
        worker={worker.name}
        now={now}
        after={openOnes.find((j) => j !== shown) ?? null}
        onBack={() => setOpen(null)}
        onOpen={(j) => go(j)}
        onFinish={() => go(shown, "finish")}
        onAbsent={() => go(shown, "absent")}
        reload={jobs.reload}
      />
    );
  }

  const nextDeposit = next && depositOf(next);
  const startsIn = (j: Slotted) => Math.round((Date.parse(j.start) - now) / 1000);
  return (
    <ScreenFrame
      title={worker?.name ?? t("jobs.title")}
      description={worker ? dayTitle(today, locale) : t("jobs.noWorker")}
      actions={
        worker && (
          <span aria-hidden className="flex size-9 items-center justify-center rounded-full bg-muted font-mono text-sm text-ink">
            {initials(worker.name)}
          </span>
        )
      }
    >
      <div className="mx-auto flex w-full max-w-md flex-col gap-4">
        {todays.length === 0 && <EmptyState title={t("jobs.none")} />}
        {next && worker && (
          <>
            <SectionTitle end={startsIn(next) > 0 ? t("jobs.next.inShort", { wait: formatWait(startsIn(next), t) }) : t("jobs.next.now")}>{t("jobs.section.next")}</SectionTitle>
            <article className="flex flex-col gap-3 rounded-xl border border-primary p-4">
              <div className="flex items-center justify-between">
                <span className="font-mono text-sm font-semibold text-ink">{span(next)}</span>
                {stageOf(next) !== "booked" ? <StageBadge job={next} stage={stageOf(next)} now={now} /> : nextDeposit && <Badge tone="positive">{t("jobs.money.deposit", { amount: money(nextDeposit) })}</Badge>}
              </div>
              <h3 className="text-2xl font-semibold text-ink">{customerOf(next).name ?? customerOf(next).phone ?? next.lead_id}</h3>
              {customerOf(next).need && <p className="text-ink">{customerOf(next).need}</p>}
              {textOf(next, "address") && <Line icon={<MapPin aria-hidden />}>{textOf(next, "address")}</Line>}
              <MoneyLine job={next} />
              <div className="grid grid-cols-2 gap-2">
                <CallLink job={next}>{t("call.call")}</CallLink>
                <NavigateLink job={next}>{t("jobs.navigate")}</NavigateLink>
              </div>
              {stageOf(next) === "booked" ? (
                <OnMyWay
                  job={next}
                  worker={worker.name}
                  onDone={() => {
                    jobs.reload();
                    go(next);
                  }}
                />
              ) : (
                <Button size="touch" onClick={() => go(next)}>
                  {t("jobs.continue")}
                  <ArrowRight aria-hidden />
                </Button>
              )}
            </article>
          </>
        )}
        {later.length > 0 && (
          <>
            <SectionTitle>{t("jobs.later")}</SectionTitle>
            <ul className="flex flex-col gap-2">
              {later.map((j) => (
                <JobRow key={keyOf(j)} job={j} now={now} onOpen={() => go(j)} />
              ))}
            </ul>
          </>
        )}
        {closed.length > 0 && (
          <>
            <SectionTitle end={closed.length}>{t("jobs.closedToday")}</SectionTitle>
            <ul className="flex flex-col gap-2">
              {closed.map((j) => (
                <JobRow key={keyOf(j)} job={j} now={now} onOpen={() => go(j)} />
              ))}
            </ul>
          </>
        )}
        {tomorrows.length > 0 && (
          <section className="flex flex-col gap-2 rounded-xl bg-muted p-4">
            <h2 className="flex justify-between text-sm font-semibold text-ink">
              {t("jobs.tomorrow", { day: dayTitle(addDays(today, 1), locale) })}
              <Count count={tomorrows.length} label={(n) => t("jobs.count.short", { n })} />
            </h2>
            <ul className="flex flex-col gap-2">
              {tomorrows.map((j) => (
                <JobRow key={keyOf(j)} job={j} now={now} onOpen={() => go(j)} />
              ))}
            </ul>
          </section>
        )}
      </div>
    </ScreenFrame>
  );
}
