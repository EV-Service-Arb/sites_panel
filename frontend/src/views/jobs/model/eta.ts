import { JOB_LIMITS } from "@evinvest/sites-contract";

import { type Failure, api } from "@/shared/api";

import { type Language, etaSms } from "./customer-text";
import type { Slotted } from "./job";

/** On the way, there in `minutes` (again while on the way: a new ETA): the customer's text, in `language` (null: not
 * texted), opened from the tap itself, iOS opening `sms:` only inside its gesture, the progress posted beside it. */
export async function tellEta(job: Slotted, worker: string, minutes: number, language: Language | null): Promise<Failure | null> {
  if (minutes < 1 || minutes > JOB_LIMITS.etaMaxMinutes) throw new Error(`eta of ${minutes} min is out of 1..${JOB_LIMITS.etaMaxMinutes}`);
  const posted = api().POST("/jobs/{brand}/{lead}/progress", {
    params: { path: { brand: job.brand, lead: job.lead_id } },
    body: { step: "on_the_way", eta_minutes: minutes },
  });
  if (language !== null) window.location.assign(etaSms(job, worker, Date.now() + minutes * 60_000, language));
  return (await posted).error ?? null;
}
