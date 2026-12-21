import { type Currency, currencyValues } from "@/shared/api/schema";

/** A currency code the API answered, as one of the panel's. */
export function currencyOf(code: string): Currency {
  const c = currencyValues.find((x) => x === code);
  if (c === undefined) throw new Error(`${code} is none of the panel's currencies`);
  return c;
}
