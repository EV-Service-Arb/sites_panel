import { CATALOGUES, type MessageKey } from "./catalogue";

export type Locale = "en" | "ru";
export type Vars = Record<string, string | number>;
export type T = (key: MessageKey, vars?: Vars) => string;


/** A `lang` attribute's value read as a locale: Russian, or English for anything else. */
export function localeOf(language: string | undefined): Locale {
  return language?.toLowerCase().startsWith("ru") ? "ru" : "en";
}

const PLURAL = /\{(\w+), plural,((?:\s*\w+\s*\{[^{}]*\})+)\s*\}/g;
const FORM = /(\w+)\s*\{([^{}]*)\}/g;

/** `{n}` is the var; `{n, plural, one {# job} other {# jobs}}` the form the locale's plural rules pick for it, `#` the count. */
export function translator(locale: Locale): T {
  const messages: Record<MessageKey, string> = CATALOGUES[locale];
  const rules = new Intl.PluralRules(locale);
  return (key, vars) => {
    const text = messages[key];
    if (!vars) return text;
    return text
      .replace(PLURAL, (whole, name: string, forms: string) => {
        const n = vars[name];
        if (typeof n !== "number") return whole;
        const byForm = new Map([...forms.matchAll(FORM)].map(([, form, body]) => [form, body]));
        const body = byForm.get(rules.select(n)) ?? byForm.get("other");
        if (body === undefined) throw new Error(`${key}: no "other" form`);
        return body.replaceAll("#", String(n));
      })
      .replace(/\{(\w+)\}/g, (whole, name: string) => (name in vars ? String(vars[name]) : whole));
  };
}
