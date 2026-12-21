import type { Assigned, RoutingCandidate, RoutingMarker, RoutingPicked, RoutingSetting } from "@/shared/api/schema";

/** What an appointment carries of its routing. */
export interface Routed {
  assigned: Assigned | null;
  pick: RoutingPicked | null;
}

export type WhyKind = "exploit" | "explore" | "only" | "operator" | "none";

export function whyKind({ assigned, pick }: Routed): WhyKind {
  if (assigned?.by != null) return "operator";
  if (pick === null) return "none";
  if (pick.candidates.length === 1) return "only";
  return pick.mode;
}

/** The candidate the pick chose. */
export function chosenOf(pick: RoutingPicked): RoutingCandidate {
  const c = pick.candidates.find((x) => x.worker_id === pick.worker_id);
  if (c === undefined) throw new Error(`a pick of calendar ${pick.calendar_id} chose worker ${pick.worker_id}, not among its candidates`);
  return c;
}

/** Thousandths of a minor unit, to the cent. */
export const cents = (millicents: number) => Math.round(millicents / 1000);

/** Millionths as a percentage ("92.5%"). */
export const pct = (ppm: number, locale: string) => new Intl.NumberFormat(locale, { style: "percent", maximumFractionDigits: 1 }).format(ppm / 1_000_000);

/** Millionths as a probability (".925", "1.00"). */
export const prob = (ppm: number) => (ppm >= 1_000_000 ? "1.00" : (ppm / 1_000_000).toFixed(3).slice(1));

/** A marker's value before and after, as its words show it ("×1.00", "3 codes", "ε 15% · 90 d"). */
export function markerValues(m: RoutingMarker, locale: string): { from: string; to: string } {
  const show = (v: RoutingSetting | null): string => {
    if (v === null) return "—";
    if (typeof v === "number") return `×${(v / 10_000).toFixed(2)}`;
    if (typeof v === "boolean") return v ? "on" : "off";
    if (v === "all") return "all";
    if (Array.isArray(v)) return `${v.length} codes`;
    return `ε ${pct(v.explore_bp * 100, locale)} · ${v.window_days} d · k ${v.prior_assignments}`;
  };
  return { from: show(m.from), to: show(m.to) };
}
