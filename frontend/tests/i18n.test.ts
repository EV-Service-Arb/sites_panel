import { describe, expect, it } from "vitest";

import { translator } from "@/shared/i18n/translate";

import en from "../messages/en.json";
import ru from "../messages/ru.json";

describe("the catalogues", () => {
  it("have the same keys: none missing in ru, none that English lacks", () => {
    expect(Object.keys(ru).sort()).toEqual(Object.keys(en).sort());
  });

  it("have no empty strings", () => {
    for (const cat of [en, ru]) expect(Object.values(cat).filter((v) => v.trim() === "")).toEqual([]);
  });
});

describe("a count", () => {
  it("takes the noun its locale's plural rules give it", () => {
    const t = translator("en");
    expect(t("cal.jobs.count", { n: 1 })).toBe("1 job");
    expect(t("cal.jobs.count", { n: 3 })).toBe("3 jobs");
    expect(t("jobs.count", { n: 1, done: 0 })).toBe("1 job · 0 done");
    expect(t("cal.places.count", { n: 1 })).toBe("1 place");
  });
});
