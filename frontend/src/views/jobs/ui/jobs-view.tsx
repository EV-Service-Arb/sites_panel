import { useResource } from "@evinvest/api/react";
import { Badge, Button, Count, Settled, Skeleton, cn, toast } from "@evinvest/uikit";
import { ArrowLeft, Check, ChevronRight, Map as MapIcon, MapPin, Phone } from "lucide-react";
import { type ReactNode, useState } from "react";

import { type Job, addDays, dayTitle, hhmm, initials, wallOf, windowOf } from "@/entities/calendar";
import { BookingBadge, PriceText, contactOf, dialable, fieldsOf, quotedPrice } from "@/entities/lead";
import { api } from "@/shared/api";
import { useLocale, useT } from "@/shared/i18n";
import { formatWait } from "@/shared/lib/format";
import { dayOfDate } from "@/shared/lib/instant";
import { useNow } from "@/shared/lib/use-now";
import { EmptyState } from "@/shared/ui/empty-state";
import { ErrorState } from "@/shared/ui/error-state";
import { notifyFailure } from "@/shared/ui/notify";
import { ScreenFrame } from "@/shared/ui/screen-frame";

import { AskReview } from "./review-sheet";

const keyOf = (j: Job) => `${j.brand}/${j.lead_id}`;

/** A job with its start, on its calendar's clock: `/jobs` answers slots only. */
type Slotted = Job & { start: string; tz: string; day: string };

function slotted(j: Job): Slotted {
  if (j.booking.start_at === null) throw new Error(`${keyOf(j)}: a job without a slot`);
  const tz = j.time_zone ?? "UTC"; // its place left every calendar: its clock is said as UTC
  return { ...j, start: j.booking.start_at, tz, day: wallOf(j.booking.start_at, tz).date };
}

/** "10:00", on the job's calendar's clock; "10:00 UTC" for a job in no calendar any more. */
const clock = (j: Slotted, iso: string) => `${hhmm(wallOf(iso, j.tz).minutes)}${j.time_zone === null ? " UTC" : ""}`;

/** A worker's own jobs (Figma 18e): today with the next one up top, tomorrow below; one opened in full. */
export function JobsView() {
  const t = useT();
  const locale = useLocale();
  const now = useNow(30_000);
  // Fixed when the screen opens (one moving with the clock would re-read on every tick); wide enough that any zone's today and tomorrow are in it.
  const [range] = useState(() => windowOf(addDays(dayOfDate(new Date()), -1), 4));
  const jobs = useResource(api(), "/jobs", { params: { query: range } });
  const [open, setOpen] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const close = async (j: Job, status: "done" | "no_show") => {
    setBusy(true);
    const { error } = await api().POST("/jobs/{brand}/{lead}/status", { params: { path: { brand: j.brand, lead: j.lead_id } }, body: { status } });
    setBusy(false);
    jobs.reload();
    if (error) return notifyFailure(error, t);
    toast.positive(t(`booking.saved.${status}`));
  };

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
  const todayOf = (tz: string) => wallOf(now, tz).date;
  const todays = list.filter((j) => j.day === todayOf(j.tz));
  const tomorrows = list.filter((j) => j.day === addDays(todayOf(j.tz), 1));
  // The header's days: the clock of the jobs' calendar, or the phone's while there is none.
  const today = todayOf(list[0]?.tz ?? Intl.DateTimeFormat().resolvedOptions().timeZone);
  const next = todays.find((j) => j.booking.status === "booked" && Date.parse(j.booking.end_at ?? j.start) > now) ?? null;
  const shown = list.find((j) => keyOf(j) === open);
  const startsIn = (j: Slotted) => Math.round((Date.parse(j.start) - now) / 1000);
  const actions = (j: Slotted) => <JobActions job={j} started={startsIn(j) <= 0} busy={busy} onClose={(s) => void close(j, s)} />;

  if (shown) return <JobDetail job={shown} startsIn={startsIn(shown)} onBack={() => setOpen(null)} actions={actions(shown)} />;
  return (
    <ScreenFrame
      title={t("jobs.title")}
      description={worker?.name ?? t("jobs.noWorker")}
      actions={
        worker && (
          <span aria-hidden className="flex size-9 items-center justify-center rounded-full bg-muted font-mono text-sm text-ink">
            {initials(worker.name)}
          </span>
        )
      }
    >
      <div className="mx-auto flex w-full max-w-md flex-col gap-4">
        <div className="flex items-baseline justify-between text-sm">
          <h2 className="font-semibold text-ink">{t("jobs.today", { day: dayTitle(today, locale) })}</h2>
          <span className="text-ink-soft">{t("jobs.count", { n: todays.length, done: todays.filter((j) => j.booking.status === "done").length })}</span>
        </div>
        {todays.length === 0 && <EmptyState title={t("jobs.none")} />}
        {next && (
          <article className="flex flex-col gap-3 rounded-xl border border-accent-warn p-4">
            <div className="flex items-center justify-between">
              <Badge tone="warn">{startsIn(next) > 0 ? t("jobs.next.in", { wait: formatWait(startsIn(next), t) }) : t("jobs.next.now")}</Badge>
              <span className="font-mono text-sm font-semibold text-ink">
                {clock(next, next.start)}
                {next.booking.end_at && `–${clock(next, next.booking.end_at)}`}
              </span>
            </div>
            <Customer job={next} big />
            <div className="grid grid-cols-2 gap-2">
              <CallLink job={next} />
              <NavigateLink job={next} />
            </div>
            {actions(next)}
          </article>
        )}
        <ul className="flex flex-col divide-y divide-border">
          {todays.map((j) => (
            <JobRow key={keyOf(j)} job={j} isNext={j === next} onOpen={() => setOpen(keyOf(j))} />
          ))}
        </ul>
        {tomorrows.length > 0 && (
          <section className="flex flex-col gap-2 rounded-xl bg-muted p-4">
            <h2 className="flex justify-between text-sm font-semibold text-ink">
              {t("jobs.tomorrow", { day: dayTitle(addDays(today, 1), locale) })}
              <Count count={tomorrows.length} label={(n) => t("jobs.count.short", { n })} />
            </h2>
            {tomorrows.map((j) => {
              const c = contactOf(j.customer ?? undefined);
              return (
                <button key={keyOf(j)} type="button" className="flex gap-3 text-left text-sm" onClick={() => setOpen(keyOf(j))}>
                  <span className="font-mono font-semibold text-ink">{clock(j, j.start)}</span>
                  <span className="truncate text-ink-soft">{[c.name, c.need, fieldsOf(j.customer ?? undefined).locality].filter(Boolean).join(" · ")}</span>
                </button>
              );
            })}
          </section>
        )}
      </div>
    </ScreenFrame>
  );
}

function JobRow({ job, isNext, onOpen }: { job: Slotted; isNext: boolean; onOpen: () => void }) {
  const t = useT();
  const c = contactOf(job.customer ?? undefined);
  const address = textOf(job, "address");
  const done = job.booking.status === "done";
  return (
    <li>
      <button type="button" className="flex w-full items-start gap-3 py-3 text-left" onClick={onOpen}>
        <span className={cn("font-mono text-sm font-semibold", done ? "text-ink-soft" : "text-ink")}>{clock(job, job.start)}</span>
        <span className="flex min-w-0 flex-1 flex-col text-sm">
          <span className={cn("flex min-w-0 items-center gap-2", done ? "text-ink-soft" : "text-ink")}>
            <span className="truncate">{c.name ?? c.phone ?? job.lead_id}</span>
            {isNext ? <Badge tone="warn">{t("jobs.next")}</Badge> : <BookingBadge booking={job.booking} />}
          </span>
          {c.need && <span className="text-ink-soft">{c.need}</span>}
          {address && <span className="truncate text-ink-soft">{address}</span>}
        </span>
        <ChevronRight aria-hidden className="size-4 text-ink-soft" />
      </button>
    </li>
  );
}

const textOf = (job: Job, key: string): string | null => {
  const v = fieldsOf(job.customer ?? undefined)[key];
  return typeof v === "string" && v.trim() !== "" ? v : null;
};

function Customer({ job, big = false }: { job: Job; big?: boolean }) {
  const c = contactOf(job.customer ?? undefined);
  const address = textOf(job, "address");
  const price = quotedPrice(job);
  return (
    <div className="flex flex-col gap-1.5">
      <h3 className={cn("font-semibold text-ink", big ? "text-2xl" : "text-lg")}>{c.name ?? c.phone ?? job.lead_id}</h3>
      {c.need && <p className="text-ink">{c.need}</p>}
      {address && (
        <p className="flex items-start gap-2 text-sm text-ink">
          <MapPin aria-hidden className="mt-0.5 size-4 text-ink-soft" />
          {address}
        </p>
      )}
      {price !== null && (
        <p className="text-sm text-ink">
          <PriceText cents={price} className="font-semibold" />
        </p>
      )}
    </div>
  );
}

function CallLink({ job }: { job: Job }) {
  const t = useT();
  const tel = dialable(contactOf(job.customer ?? undefined).phone);
  if (tel === null) return null;
  return (
    <Button asChild size="touch">
      <a href={`tel:${tel}`}>
        <Phone aria-hidden />
        {t("call.call")}
      </a>
    </Button>
  );
}

function NavigateLink({ job }: { job: Job }) {
  const t = useT();
  const address = textOf(job, "address") ?? textOf(job, "locality");
  if (address === null) return null;
  return (
    <Button asChild variant="outline" size="touch">
      <a href={`https://www.google.com/maps/search/?api=1&query=${encodeURIComponent(address)}`} target="_blank" rel="noreferrer">
        <MapIcon aria-hidden />
        {t("jobs.navigate")}
      </a>
    </Button>
  );
}

/** Done and No-show: only on a booked job, once it started (the server takes them from booked alone). */
function JobActions({ job, started, busy, onClose }: { job: Job; started: boolean; busy: boolean; onClose: (s: "done" | "no_show") => void }) {
  const t = useT();
  if (job.booking.status !== "booked") return null;
  return (
    <div className="flex flex-col gap-1">
      <div className="grid grid-cols-2 gap-2">
        <Button variant="outline" size="touch" disabled={busy || !started} onClick={() => onClose("done")}>
          <Check aria-hidden />
          {t("booking.action.done")}
        </Button>
        <Button variant="outline" size="touch" disabled={busy || !started} onClick={() => onClose("no_show")}>
          {t("booking.action.no_show")}
        </Button>
      </div>
      {!started && <p className="text-xs text-ink-soft">{t("cal.closeAfterStart")}</p>}
    </div>
  );
}

function JobDetail({ job, startsIn, onBack, actions }: { job: Slotted; startsIn: number; onBack: () => void; actions: ReactNode }) {
  const t = useT();
  const locale = useLocale();
  const c = contactOf(job.customer ?? undefined);
  const price = quotedPrice(job);
  const start = job.start;
  return (
    <ScreenFrame title={c.name ?? c.phone ?? job.lead_id}>
      <div className="mx-auto flex w-full max-w-md flex-col gap-4">
        <div className="flex items-center gap-2">
          <Button variant="ghost" size="sm" icon aria-label={t("cal.back")} onClick={onBack}>
            <ArrowLeft aria-hidden />
          </Button>
          <span className="text-sm text-ink-soft">
            {dayTitle(job.day, locale)} · {clock(job, start)}
            {job.booking.end_at && `–${clock(job, job.booking.end_at)}`}
          </span>
        </div>
        <div className="flex gap-2">
          <BookingBadge booking={job.booking} />
          {job.booking.status === "booked" && startsIn > 0 && <Badge tone="warn">{t("jobs.next.in", { wait: formatWait(startsIn, t) })}</Badge>}
        </div>
        <Card title={t("cal.customer")}>
          {c.phone && (
            <div className="flex items-center justify-between gap-2">
              <span className="font-mono text-lg text-ink">{c.phone}</span>
              <CallLink job={job} />
            </div>
          )}
          {textOf(job, "address") && (
            <div className="flex items-center justify-between gap-2">
              <span className="text-ink">{textOf(job, "address")}</span>
              <NavigateLink job={job} />
            </div>
          )}
          {c.need && <p className="rounded-md bg-muted p-2 text-ink">“{c.need}”</p>}
        </Card>
        <Card title={t("cal.picked")}>
          <dl className="grid grid-cols-(--grid-place-field) gap-x-4 gap-y-1 text-sm">
            {job.estimate_inputs && Object.keys(job.estimate_inputs).length > 0 && (
              <>
                <dt className="text-ink-soft">{t("cal.picked.job")}</dt>
                <dd className="text-ink">{Object.values(job.estimate_inputs).join(" · ")}</dd>
              </>
            )}
            {price !== null && job.flow && (
              <>
                <dt className="text-ink-soft">{t("cal.picked.price")}</dt>
                <dd className="text-ink">
                  <PriceText cents={price} className="font-semibold" /> · {t(`flow.${job.flow}`)}
                </dd>
              </>
            )}
          </dl>
        </Card>
        {actions}
        {job.booking.status === "done" && <AskReview job={job} />}
      </div>
    </ScreenFrame>
  );
}

function Card({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-2 rounded-xl border border-border p-4">
      <h3 className="font-mono text-xs uppercase tracking-wide text-ink-soft">{title}</h3>
      {children}
    </section>
  );
}
