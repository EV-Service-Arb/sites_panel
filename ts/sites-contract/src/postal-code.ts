import { LEAD_LIMITS } from "./generated/lead-limits.js";

const POSTAL_CODE = /* @__PURE__ */ new RegExp(LEAD_LIMITS.postalCode);

/** A postal code as a visitor types it ("63 000 ", "63000") in the form `lead.created` carries, or `null` when it cannot be one. */
export function postalCodeOf(raw: string | null): string | null {
  const code = (raw ?? "").replace(/\s/g, "");
  return POSTAL_CODE.test(code) ? code : null;
}
