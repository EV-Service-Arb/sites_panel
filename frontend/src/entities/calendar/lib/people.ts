const PALETTE = ["--color-chart-1", "--color-chart-2", "--color-chart-3", "--color-chart-4", "--color-chart-5", "--color-chart-6"] as const;

/** A worker's colour, by their place among the calendar's workers: the same on every screen of it. */
export function workerColor(workers: readonly { worker_id: number }[], id: number): string {
  const i = workers.findIndex((w) => w.worker_id === id);
  if (i < 0) throw new Error(`worker ${id} is not one of the calendar's`);
  return `var(${PALETTE[i % PALETTE.length]})`;
}

const words = (name: string) => name.trim().split(/\s+/).filter(Boolean);

/** "Yanis Benali" → "YB". */
export const initials = (name: string): string =>
  words(name)
    .slice(0, 2)
    .map((w) => w[0]?.toUpperCase())
    .join("");

/** "Léa Martin" → "Léa M.": a customer named in a narrow block. */
export function shortName(name: string): string {
  const w = words(name);
  return w.length < 2 ? name.trim() : `${w[0]} ${w.at(-1)?.[0]?.toUpperCase()}.`;
}
