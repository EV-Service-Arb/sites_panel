import { Button } from "@evinvest/uikit";
import { type ReactNode, useState } from "react";

import type { Job } from "@/entities/calendar";
import { useT } from "@/shared/i18n";

import { LANGUAGES, type Language, languageOf, untextable } from "../model/customer-text";

/** What to text `job`'s customer in: their language, else the one the worker picks (`ask`, `blocked` until they do);
 * null while they cannot be texted, `ask` then saying why when it is the brand's name that is missing. */
export function useTextLanguage(job: Job): { language: Language | null; ask: ReactNode; blocked: boolean } {
  const t = useT();
  const [picked, setPicked] = useState<Language | null>(null);
  const why = untextable(job);
  if (why === "no_phone") return { language: null, ask: null, blocked: false };
  if (why === "no_brand_name") return { language: null, ask: <p className="text-xs text-ink-soft">{t("jobs.text.noBrandName", { brand: job.brand })}</p>, blocked: false };
  const own = languageOf(job);
  if (own !== null) return { language: own, ask: null, blocked: false };
  const ask = (
    <div role="radiogroup" aria-label={t("jobs.text.language")} className="flex flex-wrap items-center gap-2">
      <span className="text-sm text-ink-soft">{t("jobs.text.language")}</span>
      {LANGUAGES.map((l) => (
        <Button key={l} size="sm" variant={picked === l ? "primary" : "outline"} role="radio" aria-checked={picked === l} onClick={() => setPicked(l)}>
          {new Intl.DisplayNames([l], { type: "language" }).of(l)}
        </Button>
      ))}
    </div>
  );
  return { language: picked, ask, blocked: picked === null };
}
