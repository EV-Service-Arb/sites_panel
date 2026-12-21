import { JOB_LIMITS } from "@evinvest/sites-contract";
import { cn, toast } from "@evinvest/uikit";
import { Camera, Loader2 } from "lucide-react";
import { useId, useState } from "react";

import { type PhotoRole, PhotoTile, jpegOf } from "@/entities/job";
import { api } from "@/shared/api";
import { useT } from "@/shared/i18n";
import { notifyFailure } from "@/shared/ui/notify";

import { type Slotted, clock } from "../model/job";

/** A job's photos of `roles`, and with `add` a tile taking new ones of that role from the camera. */
export function Photos({ job, roles, add, onAdded }: { job: Slotted; roles: readonly PhotoRole[]; add?: PhotoRole; onAdded?: () => void }) {
  const t = useT();
  const id = useId();
  const [sent, setSent] = useState<number | null>(null);
  const photos = job.photos.filter((p) => roles.includes(p.role));
  const full = job.photos.length >= JOB_LIMITS.photosPerJob;
  const path = { brand: job.brand, lead: job.lead_id };

  const take = async (files: readonly File[], role: PhotoRole) => {
    for (const file of files) {
      const body = await jpegOf(file);
      if (body.size > JOB_LIMITS.photoMaxBytes) {
        toast.error(t("jobs.photo.tooBig"));
        continue;
      }
      setSent(0);
      const { error } = await api().upload("post", "/jobs/{brand}/{lead}/photos", { params: { path, query: { role } }, body, onProgress: setSent });
      setSent(null);
      if (error) {
        notifyFailure(error, t);
        break;
      }
    }
    onAdded?.();
  };

  if (photos.length === 0 && add === undefined) return null;
  return (
    <div className="grid grid-cols-3 gap-2">
      {photos.map((p) => (
        <PhotoTile key={p.id} photo={p} at={clock(job, p.uploaded_at)} src={api().url("/jobs/{brand}/{lead}/photos/{photo}", { path: { ...path, photo: p.id } }).href} />
      ))}
      {add !== undefined && (
        <label
          htmlFor={id}
          aria-disabled={full || sent !== null}
          className={cn(
            "flex aspect-square cursor-pointer flex-col items-center justify-center gap-1 rounded-lg border border-dashed border-border text-xs text-ink-soft",
            "aria-disabled:pointer-events-none aria-disabled:opacity-50",
          )}
        >
          {sent === null ? <Camera aria-hidden className="size-5" /> : <Loader2 aria-hidden className="size-5 animate-spin" />}
          {sent === null ? (full ? t("jobs.photo.full", { n: JOB_LIMITS.photosPerJob }) : t("jobs.photo.add")) : `${Math.round(sent * 100)} %`}
          <input
            id={id}
            type="file"
            accept="image/*"
            capture="environment"
            multiple
            className="sr-only"
            disabled={full || sent !== null}
            onChange={(e) => {
              const files = [...(e.currentTarget.files ?? [])]; // copied: clearing the value below empties the list
              if (files.length > 0) void take(files, add);
              e.currentTarget.value = "";
            }}
          />
        </label>
      )}
    </div>
  );
}
