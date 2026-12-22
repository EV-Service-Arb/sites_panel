// The vectors panel_core is held to, through its wasm build: a smoke that the binding answers them.
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { beforeAll, describe, expect, it } from "vitest";
import { checkBookingConfig, checkPlaceLive, checkPricingModel, ready } from "../src/checks/index.js";

const DIR = join(import.meta.dirname, "../../../contracts/vectors");
const read = (path: string): any => JSON.parse(readFileSync(join(DIR, path), "utf8"));
const each = (dir: string): [string, any][] => readdirSync(join(DIR, dir)).filter(f => f.endsWith(".json")).sort().map(f => [f, read(join(dir, f))]);
const set = (problems: readonly { path: string; code: string }[]) => problems.map(p => `${p.path} ${p.code}`).sort();

beforeAll(ready);

describe("pricing", () => {
  it.each(each("pricing/valid"))("%s is accepted and written back unchanged", (_, model) => {
    expect(checkPricingModel(model)).toEqual({ problems: [], model });
  });

  it.each(each("pricing/invalid"))("%s is refused for what it says", (_, v) => {
    const checked = checkPricingModel(v.model);
    expect(checked.model).toBeNull();
    expect(set(checked.problems)).toEqual(set(v.problems));
  });

  it.each((read("pricing/locales.json") as any[]).map(c => [c.name, c]))("%s", (_, c) => {
    expect(set(checkPricingModel(c.model, c.locales).problems)).toEqual(set(c.problems));
  });

  it("names what a problem's words need", () => {
    expect(checkPricingModel({}).problems).toContainEqual({ path: "format", code: "format", vars: { format: 1 } });
  });
});

describe("booking", () => {
  it.each(each("booking/valid"))("%s is kept as it came", (_, config) => {
    expect(checkBookingConfig(config)).toEqual({ problems: [], config });
  });

  it.each(each("booking/invalid"))("%s is refused for what it says", (_, v) => {
    const checked = checkBookingConfig(v.config);
    expect(checked.config).toBeNull();
    expect(set(checked.problems)).toEqual(set(v.problems));
  });
});

describe("place", () => {
  it.each((read("place.json") as any[]).map(c => [c.name, c]))("%s", (_, c) => {
    const { live, problems } = checkPlaceLive(c.settings);
    expect(live).toEqual(c.live);
    expect(set(problems)).toEqual(set(c.problems));
  });
});
