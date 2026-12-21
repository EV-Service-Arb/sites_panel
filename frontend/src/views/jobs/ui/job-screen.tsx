import { Badge, Button, toast } from "@evinvest/uikit";
import { Ban, CalendarDays, Check, CircleCheck, Clock, MapPin, Timer } from "lucide-react";
import { useState } from "react";

import { api } from "@/shared/api";
import { useT } from "@/shared/i18n";
import { notifyFailure } from "@/shared/ui/notify";
import { ScreenFrame } from "@/shared/ui/screen-frame";

import { tellEta } from "../model/eta";
import { type Slotted, clock, customerOf, depositOf, isClosed, paidOf, span, stageOf } from "../model/job";
import { EtaCard, OnMyWay } from "./eta";
import { CollectForm } from "./finish";
import { BackRow, InfoCard, JobRow, Line, SectionTitle, StageBadge, Stepper, useMoney } from "./parts";
import { Photos } from "./photos";
import { useTextLanguage } from "./language-pick";
import { AskReview } from "./review-sheet";

const STEP_AT = { on_the_way: 0, on_site: 1, done: 3, paid: 4 } as const;

export interface JobScreenProps {
  job: Slotted;
  worker: string;
  now: number;
  /** Today's next open job after this one, once this one is closed. */
  after: Slotted | null;
  onBack: () => void;
  onOpen: (j: Slotted) => void;
  onFinish: () => void;
  onAbsent: () => void;
  reload: () => void;
}

/** One job as its course stands: booked, on the way (J2), on site (J3), closed (J6). */
export function JobScreen({ job, worker, now, after, onBack, onOpen, onFinish, onAbsent, reload }: JobScreenProps) {
  const t = useT();
  const money = useMoney();
  const [busy, setBusy] = useState(false);
  const c = customerOf(job);
  const stage = stageOf(job);
  const at = stage in STEP_AT ? STEP_AT[stage as keyof typeof STEP_AT] : null;
  const closed = isClosed(stage);
  const text = useTextLanguage(job);

  const arrive = async () => {
    setBusy(true);
    const { error } = await api().POST("/jobs/{brand}/{lead}/progress", { params: { path: { brand: job.brand, lead: job.lead_id } }, body: { step: "on_site" } });
    setBusy(false);
    if (error) return notifyFailure(error, t);
    reload();
  };
  const late = async () => {
    const eta = job.booking.progress?.eta_at;
    if (eta === null || eta === undefined) throw new Error(`${job.lead_id}: running late without an ETA`);
    setBusy(true);
    const failed = await tellEta(job, worker, Math.max(0, Math.ceil((Date.parse(eta) - Date.now()) / 60_000)) + 15, text.language);
    setBusy(false);
    if (failed !== null) notifyFailure(failed, t);
    else {
      toast.positive(t("jobs.late.saved"));
      reload();
    }
  };

  const paid = paidOf(job);
  const deposit = depositOf(job);
  return (
    <ScreenFrame title={c.name ?? c.phone ?? job.lead_id}>
      <div className="mx-auto flex w-full max-w-md flex-col gap-4">
        <BackRow label={t("jobs.today.short")} onBack={onBack} />
        {at !== null && <Stepper at={at} />}
        {stage === "paid" && (
          <section className="flex flex-col gap-1 rounded-xl border border-tint-positive-edge bg-tint-positive-wash p-4">
            <p className="flex items-center gap-2 text-2xl font-semibold text-positive-ink">
              <CircleCheck aria-hidden className="size-6" />
              {paid ? t("jobs.badge.paid", { amount: money(paid) }) : t("jobs.step.paid")}
            </p>
            <p className="text-sm text-ink-soft">
              {[
                ...(deposit ? [t("jobs.paid.deposit", { amount: money(deposit) })] : []),
                ...job.payments.map((p) => {
                  const vars = { amount: money({ cents: p.billed, currency: p.currency }), time: clock(job, p.at) };
                  return p.method === null ? t("jobs.paid.entered", vars) : t("jobs.paid.onSite", { ...vars, method: t(`payment.method.${p.method}`) });
                }),
              ].join(" + ")}
            </p>
          </section>
        )}
        <div className="flex items-center justify-between">
          <span className="font-mono text-sm text-ink">{span(job)}</span>
          {closed ? <Badge tone={stage === "no_show" ? "error" : "positive"}>{t(stage === "no_show" ? "booking.status.no_show" : "jobs.closed")}</Badge> : <StageBadge job={job} stage={stage} now={now} />}
        </div>
        {c.need && <p className="text-ink">{c.need}</p>}

        {stage === "on_the_way" && <EtaCard job={job} worker={worker} language={text.language} />}
        {!closed && (
          <InfoCard job={job}>
            {stage === "on_site" && job.booking.progress && (
              <Line icon={<Clock aria-hidden />}>
                {job.booking.end_at === null
                  ? t("jobs.arrived", { time: clock(job, job.booking.progress.at) })
                  : t("jobs.arrived.till", { time: clock(job, job.booking.progress.at), end: clock(job, job.booking.end_at) })}
              </Line>
            )}
            {stage === "held" && job.booking.hold_until && <Line icon={<Timer aria-hidden />}>{t("jobs.held", { time: clock(job, job.booking.hold_until) })}</Line>}
          </InfoCard>
        )}

        {stage === "on_site" && <SectionTitle end={t("jobs.optional")}>{t("jobs.photos.before")}</SectionTitle>}
        {stage === "on_site" ? <Photos job={job} roles={["before"]} add="before" onAdded={reload} /> : closed && <Photos job={job} roles={["before", "work", "door"]} />}

        {stage === "booked" && (
          <>
            <OnMyWay job={job} worker={worker} onDone={reload} />
            <Button variant="outline" size="touch" disabled={busy} onClick={() => void arrive()}>
              <MapPin aria-hidden />
              {t("jobs.arrive")}
            </Button>
          </>
        )}
        {stage === "on_the_way" && (
          <>
            <Button size="touch" disabled={busy} onClick={() => void arrive()}>
              <MapPin aria-hidden />
              {t("jobs.arrive")}
            </Button>
            {text.ask}
            <Button variant="outline" size="touch" disabled={busy || text.blocked} onClick={() => void late()}>
              <Clock aria-hidden />
              {t("jobs.late")}
            </Button>
          </>
        )}
        {stage === "on_site" && (
          <>
            <Button size="touch" onClick={onFinish}>
              <Check aria-hidden />
              {t("jobs.jobDone")}
            </Button>
            <Button variant="destructive" size="touch" onClick={onAbsent}>
              <Ban aria-hidden />
              {t("jobs.absent")}
            </Button>
          </>
        )}
        {stage === "done" && <CollectForm job={job} onPaid={reload} />}
        {(stage === "done" || stage === "paid") && <AskReview job={job} />}
        {stage === "no_show" && <p className="text-sm text-ink-soft">{t("jobs.absent.recorded")}</p>}
        {closed && after && (
          <>
            <SectionTitle>{t("jobs.section.next")}</SectionTitle>
            <ul>
              <JobRow job={after} now={now} onOpen={() => onOpen(after)} />
            </ul>
          </>
        )}
        {closed && (
          <Button variant="outline" size="touch" onClick={onBack}>
            <CalendarDays aria-hidden />
            {t("jobs.backToday")}
          </Button>
        )}
      </div>
    </ScreenFrame>
  );
}
