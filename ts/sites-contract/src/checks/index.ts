// panel_core's checks compiled to wasm (crates/panel_checks, `nix run .#checks-wasm`): one source for both sides.
import init, * as wasm from "./generated/panel_checks.js";
import base64 from "./generated/panel_checks_wasm.js";
import type { BookingCode } from "../generated/booking-codes.js";
import type { PlaceCode } from "../generated/place-codes.js";
import type { PricingCode } from "../generated/pricing-codes.js";
import type { BookingConfig, PlaceLive, PricingModel } from "../generated/types.js";

/** One thing wrong with a place's settings: its path (`phone`, `hours[0].opens`, `booking.providers.cal_com.url`) and why. */
export interface PlaceProblem {
  path: string;
  code: PlaceCode | BookingCode;
}

/**
 * One thing wrong with a model: its path from the model's root (`inputs[0].options[2].addCents`,
 * `""` for the model itself), its code, and what the code's words need (`{ min, max }`, `{ id }`, `{ locale }`).
 */
export interface PricingProblem {
  path: string;
  code: PricingCode;
  vars: Readonly<Record<string, string | number>>;
}

/** One thing wrong with a place's `booking`: where below it (`""`, `default`, `providers.cal_com.url`) and why. */
export interface BookingProblem {
  path: string;
  code: BookingCode;
}

let loaded: Promise<void> | undefined;
let instantiated = false;

/** Instantiates the checks, once; every check throws until it has resolved. */
export function ready(): Promise<void> {
  loaded ??= init({ module_or_path: Uint8Array.from(atob(base64), c => c.charCodeAt(0)) }).then(() => {
    instantiated = true;
  });
  return loaded;
}

// `undefined` is no JSON; the checks read it as the `null` they refuse.
function json(v: unknown): string {
  if (!instantiated) throw new Error("@evinvest/sites-contract/checks: await ready() before a check");
  return JSON.stringify(v) ?? "null";
}

/**
 * A place's live settings checked field by field (`contracts/vectors/place.json`): the fields
 * that pass, and every problem of those that do not. The panel refuses settings with any
 * problem; a site keeps what passed and serves its baked config for the rest. A field set to
 * `null` is left out, as if absent.
 */
export function checkPlaceLive(body: unknown): { live: PlaceLive; problems: PlaceProblem[] } {
  return JSON.parse(wasm.checkPlaceLive(json(body)));
}

/**
 * Every reason `value` is not a pricing model, and the model when there is none: taken whole or
 * not at all, unknown fields refused. With `locales`, a model a site can show: every input and
 * option labelled in each of them.
 */
export function checkPricingModel(value: unknown, locales: readonly string[] = []): { problems: PricingProblem[]; model: PricingModel | null } {
  return JSON.parse(wasm.checkPricingModel(json(value), [...locales]));
}

/** A place's `booking` checked whole: every problem, and the config when there is none. */
export function checkBookingConfig(v: unknown): { problems: BookingProblem[]; config: BookingConfig | null } {
  return JSON.parse(wasm.checkBookingConfig(json(v)));
}
