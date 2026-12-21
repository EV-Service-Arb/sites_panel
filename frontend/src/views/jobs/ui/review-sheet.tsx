import { Button, Skeleton, toast } from "@evinvest/uikit";
import { Copy, Loader2, MessageSquare, QrCode, Star } from "lucide-react";
import qrcode from "qrcode-generator";
import { useEffect, useState } from "react";

import type { Job } from "@/entities/calendar";
import { contactOf } from "@/entities/lead";
import { useT } from "@/shared/i18n";
import { REVIEW_EVENT, tellHost } from "@/shared/lib/host-events";
import { PanelOverlay } from "@/shared/ui/panel-overlay";

import { reviewSms } from "../model/customer-text";
import { useTextLanguage } from "./language-pick";

/** The host's `sa:review`, read as untrusted: the url, `null` (no review page), or `undefined` when it is another job's. */
function urlOf(detail: unknown, brand: string, lead: string): string | null | undefined {
  const d = typeof detail === "object" && detail !== null ? (detail as Record<string, unknown>) : null;
  if (d === null || typeof d.brand !== "string" || typeof d.lead !== "string" || !(d.url === null || typeof d.url === "string"))
    throw new Error(`${REVIEW_EVENT}: ${JSON.stringify(detail)} is not { brand, lead, url: string | null }`);
  return d.brand === brand && d.lead === lead ? d.url : undefined;
}

/** "Ask for a review" on a done job, and its sheet (Figma 10-3816): the job's tagged review link as a QR, an sms and a copy. */
export function AskReview({ job }: { job: Job }) {
  const t = useT();
  const [open, setOpen] = useState(false);
  const [url, setUrl] = useState<string | null | undefined>(undefined);
  const { brand, lead_id: lead } = job;
  useEffect(() => {
    if (!open) return;
    const take = (e: Event) => {
      const got = urlOf((e as CustomEvent<unknown>).detail, brand, lead);
      if (got !== undefined) setUrl(got);
    };
    window.addEventListener(REVIEW_EVENT, take);
    tellHost("sa:review-request", { brand, lead });
    return () => window.removeEventListener(REVIEW_EVENT, take);
  }, [open, brand, lead]);

  const c = contactOf(job.customer ?? undefined);
  const who = c.name?.trim().split(/\s+/)[0] ?? t("jobs.review.customer");
  const text = useTextLanguage(job);
  const ready = typeof url === "string" ? url : null;
  return (
    <div className="flex flex-col gap-2">
      <Button
        size="touch"
        onClick={() => {
          setUrl(undefined);
          setOpen(true);
        }}
      >
        <Star aria-hidden />
        {t("jobs.review.ask")}
      </Button>
      <p className="text-center text-xs text-ink-soft">{t("jobs.review.hint")}</p>
      <PanelOverlay open={open} onOpenChange={setOpen} title={[job.brand_name ?? job.brand, job.location].filter(Boolean).join(" · ")} desktop="dialog">
        <div className="flex flex-col items-center gap-3 text-center">
          {url === undefined ? (
            <div className="flex aspect-square w-64 items-center justify-center rounded-xl bg-muted" role="status" aria-label={t("jobs.review.loading")}>
              <Loader2 aria-hidden className="size-6 animate-spin text-ink-soft" />
            </div>
          ) : url === null ? (
            <div className="flex aspect-square w-64 flex-col items-center justify-center gap-2 rounded-xl border border-dashed border-border p-6">
              <QrCode aria-hidden className="size-8 text-ink-soft" />
              <p className="font-semibold text-ink">{t("jobs.review.none")}</p>
              <p className="text-sm text-ink-soft">{t("jobs.review.none.why")}</p>
            </div>
          ) : (
            <>
              <Qr text={url} label={t("jobs.review.qr")} />
              <span className="font-mono text-xs text-ink-soft">{shortOf(url)}</span>
            </>
          )}
          {url === undefined && <Skeleton className="h-4 w-48" />}
          {url !== null && (
            <>
              <p className="text-lg font-semibold text-ink">{t("jobs.review.show", { name: who })}</p>
              <p className="text-sm text-ink-soft">{t("jobs.review.show.why")}</p>
            </>
          )}
          {url !== null && text.ask}
          {(text.language !== null || text.blocked) && (
            <Button asChild size="touch" className="w-full">
              <a
                href={ready === null || text.language === null ? undefined : reviewSms(job, ready, text.language)}
                aria-disabled={ready === null || text.language === null}
                className="aria-disabled:pointer-events-none aria-disabled:opacity-50"
              >
                <MessageSquare aria-hidden />
                {t("jobs.review.text", { name: who })}
              </a>
            </Button>
          )}
          <Button
            variant="outline"
            size="touch"
            className="w-full"
            disabled={ready === null}
            onClick={() => ready && void navigator.clipboard.writeText(ready).then(() => toast.positive(t("jobs.review.copied")))}
          >
            <Copy aria-hidden />
            {t("jobs.review.copy")}
          </Button>
        </div>
      </PanelOverlay>
    </div>
  );
}

/** `aquafix.top/avis/royat`: what the QR opens, without its query. */
function shortOf(url: string): string {
  const u = new URL(url);
  return decodeURI(`${u.host}${u.pathname}`);
}

/** Black on white whatever the theme: a camera reads dark modules on a light ground. */
function Qr({ text, label }: { text: string; label: string }) {
  const qr = qrcode(0, "M");
  qr.addData(text);
  qr.make();
  const size = qr.getModuleCount();
  let path = "";
  for (let r = 0; r < size; r++) for (let c = 0; c < size; c++) if (qr.isDark(r, c)) path += `M${c} ${r}h1v1h-1z`;
  return (
    <svg role="img" aria-label={label} viewBox={`-3 -3 ${size + 6} ${size + 6}`} shapeRendering="crispEdges" className="aspect-square w-64 rounded-xl bg-white">
      <path d={path} fill="black" />
    </svg>
  );
}
