import { JOB_LIMITS } from "@evinvest/sites-contract";
import { Button, Textarea, toast } from "@evinvest/uikit";
import { Ban, Clock, MapPin } from "lucide-react";
import { useState } from "react";

import { api } from "@/shared/api";
import { useT } from "@/shared/i18n";
import { notifyFailure } from "@/shared/ui/notify";
import { ScreenFrame } from "@/shared/ui/screen-frame";

import { type Slotted, clock, customerOf, textOf } from "../model/job";
import { BackRow, Line, SectionTitle } from "./parts";
import { Photos } from "./photos";

/** J5: the customer is not there; on site since arrival, a photo of the door, a note, then the no-show. */
export function AbsentScreen({ job, now, onBack, onPhotos, onClosed }: { job: Slotted; now: number; onBack: () => void; onPhotos: () => void; onClosed: () => void }) {
  const t = useT();
  const c = customerOf(job);
  const [note, setNote] = useState("");
  const [busy, setBusy] = useState(false);
  const arrived = job.booking.progress;
  if (arrived === null || arrived.step !== "on_site") throw new Error(`${job.lead_id}: no-show asked before being on site`);
  const door = job.photos.some((p) => p.role === "door");
  const address = textOf(job, "address");

  const mark = async () => {
    setBusy(true);
    const { error } = await api().POST("/jobs/{brand}/{lead}/status", {
      params: { path: { brand: job.brand, lead: job.lead_id } },
      body: { status: "no_show", note: note.trim() === "" ? null : note.trim() },
    });
    setBusy(false);
    if (error) return notifyFailure(error, t);
    toast.positive(t("booking.saved.no_show"));
    onClosed();
  };

  return (
    <ScreenFrame title={t("jobs.absent.title")}>
      <div className="mx-auto flex w-full max-w-md flex-col gap-4">
        <BackRow label={c.name ?? c.phone ?? job.lead_id} onBack={onBack} />
        <p className="text-sm text-ink-soft">{t("jobs.absent.why")}</p>
        <section className="flex flex-col gap-3 rounded-xl border border-border p-4">
          <Line icon={<Clock aria-hidden />} className="text-accent-warn">
            {t("jobs.absent.waited", { from: clock(job, arrived.at), to: clock(job, now), min: Math.max(0, Math.floor((now - Date.parse(arrived.at)) / 60_000)) })}
          </Line>
          {address && <Line icon={<MapPin aria-hidden />}>{t("jobs.absent.at", { address, time: clock(job, arrived.at) })}</Line>}
        </section>
        <SectionTitle end={t("jobs.required")}>{t("jobs.photos.door")}</SectionTitle>
        <Photos job={job} roles={["door"]} add="door" onAdded={onPhotos} />
        <Textarea aria-label={t("jobs.note")} placeholder={t("jobs.note.door")} maxLength={JOB_LIMITS.noteMaxChars} value={note} onChange={(e) => setNote(e.target.value)} />
        <Button variant="destructive" size="touch" disabled={busy || !door} onClick={() => void mark()}>
          <Ban aria-hidden />
          {t("jobs.absent.mark")}
        </Button>
        {!door && <p className="text-center text-xs text-ink-soft">{t("jobs.photos.door.why")}</p>}
      </div>
    </ScreenFrame>
  );
}
