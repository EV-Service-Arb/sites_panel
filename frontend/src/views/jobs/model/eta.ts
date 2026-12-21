import { JOB_LIMITS } from "@evinvest/sites-contract";

import { dialable } from "@/entities/lead";
import { type Failure, api } from "@/shared/api";
import type { T } from "@/shared/i18n";

import { type Slotted, clock, customerOf, firstName } from "./job";

/** The text telling the customer when the worker will be there; null without a number to text. */
export function etaSms(job: Slotted, worker: string, etaAt: string | number, t: T): string | null {
  const tel = dialable(customerOf(job).phone);
  if (tel === null) return null;
  const name = firstName(customerOf(job).name);
  const vars = { worker: firstName(worker) ?? worker, brand: job.brand, time: clock(job, etaAt) };
  const body = name === null ? t("jobs.eta.sms.noName", vars) : t("jobs.eta.sms", { ...vars, name });
  return `sms:${tel}?body=${encodeURIComponent(body)}`;
}

/** On the way, there in `minutes` (again while on the way: a new ETA): the customer's text opened from the tap itself, iOS
 * opening `sms:` only inside its gesture, the progress posted beside it. */
export async function tellEta(job: Slotted, worker: string, minutes: number, t: T): Promise<Failure | null> {
  if (minutes < 1 || minutes > JOB_LIMITS.etaMaxMinutes) throw new Error(`eta of ${minutes} min is out of 1..${JOB_LIMITS.etaMaxMinutes}`);
  const posted = api().POST("/jobs/{brand}/{lead}/progress", {
    params: { path: { brand: job.brand, lead: job.lead_id } },
    body: { step: "on_the_way", eta_minutes: minutes },
  });
  const sms = etaSms(job, worker, Date.now() + minutes * 60_000, t);
  if (sms !== null) window.location.assign(sms);
  return (await posted).error ?? null;
}
