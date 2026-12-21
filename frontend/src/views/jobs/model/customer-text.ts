import type { Job } from "@/entities/calendar";
import { dialable } from "@/entities/lead";

import { type Slotted, clock, customerOf, firstName } from "./job";

const named = (name: string | null) => (name === null ? "" : ` ${name}`);

/** What a worker texts the customer from their own phone, in the customer's language: never the worker's UI's. */
const TEXTS = {
  fr: {
    eta: (brand: string, name: string | null, worker: string, time: string) => `${brand} : Bonjour${named(name)}, c'est ${worker}. Je suis en route, j'arrive à ${time}.`,
    review: (brand: string, name: string | null, url: string) => `${brand} : Merci${named(name)} ! Votre avis compte beaucoup pour nous : ${url}`,
  },
  en: {
    eta: (brand: string, name: string | null, worker: string, time: string) => `${brand}: Hi${named(name)}, it's ${worker}. I'm on my way, I'll be there at ${time}.`,
    review: (brand: string, name: string | null, url: string) => `${brand}: Thank you${named(name)}! Your review means a lot to us: ${url}`,
  },
} as const;

export type Language = keyof typeof TEXTS;
export const LANGUAGES = Object.keys(TEXTS) as Language[];

/** The customer's language as their lead says it; null: it says none, or one there are no texts in — the worker picks. */
export const languageOf = (job: Job): Language | null => (job.locale !== null && Object.hasOwn(TEXTS, job.locale) ? (job.locale as Language) : null);

/** Why the customer cannot be texted: no number to text, or no landing of the brand has said its name. */
export function untextable(job: Job): "no_phone" | "no_brand_name" | null {
  if (dialable(customerOf(job).phone) === null) return "no_phone";
  return job.brand_name === null ? "no_brand_name" : null;
}

function sms(job: Job, body: (brand: string, name: string | null) => string): string {
  const tel = dialable(customerOf(job).phone);
  if (tel === null || job.brand_name === null) throw new Error(`${job.brand}/${job.lead_id}: texted while ${untextable(job)}`);
  return `sms:${tel}?body=${encodeURIComponent(body(job.brand_name, firstName(customerOf(job).name)))}`;
}

/** The text telling the customer when the worker will be there. */
export const etaSms = (job: Slotted, worker: string, etaAt: string | number, language: Language) =>
  sms(job, (brand, name) => TEXTS[language].eta(brand, name, firstName(worker) ?? worker, clock(job, etaAt)));

/** The review ask: the brand, and the job's review link. */
export const reviewSms = (job: Job, url: string, language: Language) => sms(job, (brand, name) => TEXTS[language].review(brand, name, url));
