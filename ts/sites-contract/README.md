# @evinvest/sites-contract

The Service-Arb sites ↔ panel contract, in TS: what a landing reads from the panel and sends
to it. Its source is the panel — `crates/panel_core` and `contracts/proto/sa/v1` in
[EV-Service-Arb/sites_panel](https://github.com/EV-Service-Arb/sites_panel) — and this is its
only TS form. Its one dependency is `@evinvest/experiments` (zero-dep), no Node imports: it is bundled into landing pages and
the panel's front end. The wasm is embedded as base64 in a JS module: nothing resolves a `.wasm` file, in Node or a bundler.

```text
src/generated/*.ts         panel_core's shapes, vocabularies and limits (`nix run .#gen`), a
                           module per constant
src/generated/wire.ts      the protos as protojson: the envelope, every type's properties
src/checks/                "@evinvest/sites-contract/checks": panel_core's own checks as wasm
                           (crates/panel_checks, `nix run .#checks-wasm`, committed) —
                           await ready(), then checkPlaceLive, checkPricingModel,
                           checkBookingConfig
src/*.ts                   what a page runs, again in TS, held to contracts/vectors with
                           panel_core:
  price      priceOf                          booking     bookingRequested, isLeadRef
  phone      normalizePhone, phoneProblem     message-ref messageRefOf: a ref as typed
  ingest     siteEvent, ingestBody, uuidV7, isOpaqueId: the only way a site builds an event
  experiments parseLiveExperiments, declarationProblem; validWeights, validHoldout are
             @evinvest/experiments' (what applyOverrides takes), re-exported
```

The root (`.`) never imports the wasm: a page bundles what it runs and not the panel's checks.
Checks answer `{ path, code }` problems, never words: a site logs them, the panel's editor says
each code in its own copy.

Release: bump `version`, commit, push the tag `@evinvest/sites-contract-v<version>`; CI
(`release-npm.yml`) publishes it.
