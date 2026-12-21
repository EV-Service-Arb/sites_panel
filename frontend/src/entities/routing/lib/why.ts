import type { Assigned, RoutingCandidate, RoutingPick } from "@/shared/api/schema";

/** What an appointment carries of its routing. */
export interface Routed {
  assigned: Assigned | null;
  pick: RoutingPick | null;
}

export type WhyKind = "exploit" | "explore" | "only" | "operator" | "none";

export function whyKind({ assigned, pick }: Routed): WhyKind {
  if (assigned?.by != null) return "operator";
  if (pick === null) return "none";
  if (pick.candidates.length === 1) return "only";
  return pick.mode;
}

/**
 * Whom the pick chose. shortcut: the journaled why names no chosen worker, so an explore pick's is
 * found again by its rule (eligible by id, the (draw / 10 000) mod n-th); a `worker_id` on the why
 * removes this.
 */
export function chosenOf(pick: RoutingPick): RoutingCandidate {
  const n = pick.candidates.length;
  const c = pick.mode === "exploit" ? pick.candidates[0] : pick.candidates.toSorted((a, b) => a.worker_id - b.worker_id)[Math.floor(pick.draw / 10_000) % n];
  if (c === undefined) throw new Error(`a pick of calendar ${pick.calendar_id} without candidates`);
  return c;
}

/** Thousandths of a minor unit, to the cent. */
export const cents = (millicents: number) => Math.round(millicents / 1000);

/** Millionths as a percentage ("92.5%"). */
export const pct = (ppm: number, locale: string) => new Intl.NumberFormat(locale, { style: "percent", maximumFractionDigits: 1 }).format(ppm / 1_000_000);

/** Millionths as a probability (".925", "1.00"). */
export const prob = (ppm: number) => (ppm >= 1_000_000 ? "1.00" : (ppm / 1_000_000).toFixed(3).slice(1));
