# Architecture

sites_panel is the Service-Arb sites business — the leads journal and its projections, places,
pricing, experiments, booking, invoices — behind the conductor. The conductor
signs people in, holds the source keys and the Telegram bot, and calls this service with an
assertion it signs for each request; sites_panel trusts nothing else. § numbers in the code refer
to `SA-PANEL-SPEC.md`.

```text
browser ─session─▶ conductor ──User assertion──────────▶ /api/v1/*             (its /api/sites/*)
landings, bots ─HMAC─▶ conductor ──Source assertion + body─▶ /api/ingest/v1/*
conductor's hubs ──Conductor assertion─────────────────▶ /api/conductor/*      (live, Telegram)
landings ─────────────────────────────── no assertion ─▶ /api/internal/*
providers ────────────────────────────── no assertion ─▶ /api/hooks/booking/*
browser ─────────────────── through the conductor ─────▶ /mfe/*                (its /mfe/sites/*)
```

A cargo workspace of six crates; dependencies point inwards only.

```text
contracts/proto/sa/v1/events.proto   sa.funnel.v1: the Event envelope, the ingest request and
                                     answer, one properties message per type@version
contracts/vectors/                   the site ↔ panel contract's vectors, read in place by the
                                     Rust tests and ts/sites-contract's (see The contract with
                                     the sites)
contracts/proto/scope/v1/            banking's ScopeLedger, vendored: the invoices
crates/panel_contracts/              those protos, generated at build time: prost messages + pbjson
                                     serde (protojson); tonic clients for the ledger
crates/panel_core/                   no I/O: no database, network, clock or randomness
  src/ids.rs                         EventId (UUIDv7, ev_lib's Id), location/lead/job ids; a brand
                                     is sa_wire's BrandId; a refusal is `Invalid` (lib.rs)
  src/event.rs                       Envelope, TypeKey (type@version), KeyGrant: which kind and
                                     brands a key may write
  src/fact.rs                        the registered types, typed (Fact), and what each needs of
                                     its subject
  src/lead.rs                        Stage, and fold: a lead's facts → its stage and stage times
  src/notify.rs                      the notes: the texts and their code entities, the buttons
                                     (the rules and the wire shape are `sa_alerts`')
  src/experiment.rs                  a brand's experiments as configuration: a declaration
                                     checked, an admin's patch, the fold to declared / override /
                                     effective, the landings' rules for an override field
  src/analytics.rs                   what PostHog is told of a lead event (name, properties
                                     without PII, the person)
  src/place.rs                       a place's live settings (PlaceLive), checked field by
                                     field; a change and who made it
  src/pricing.rs                     a brand's price list (PricingModel): checked, priced to
                                     the cent
  src/booking.rs                     providers, a place's booking config and its URL rule, a
                                     lead's booking folded
  src/calendar.rs                    a calendar's settings, its grid of starts, who is free
  src/routing.rs                     coverage by postal code, a worker's ev and score, the ranking,
                                     the pick and its why
  src/phone.rs                       a typed phone number as the funnel reads it (E.164)
crates/panel_checks/                 panel_core's checks of a place's settings, a pricing model and a
                                     booking config, JSON in and out, compiled to wasm (`nix run
                                     .#checks-wasm`) into ts/sites-contract/src/checks/generated,
                                     committed
crates/panel/                        the engine
  src/lib.rs                         the `Panel` facade: ingest under a grant, PII, rebuild
  src/wire.rs                        protojson → the core: one event decoded and checked; the
                                     registry (type@version → properties message → Fact)
  src/seal.rs                        XChaCha20-Poly1305 at rest: PII, the notes
  src/store/                         SQLite (runtime sqlx queries, embedded migrations/,
                                     applied on open; writes BEGIN IMMEDIATE)
  src/store/events.rs                the journal
  src/store/projections.rs           leads, calls, payments
  src/notifications.rs               the fan-out into notes, and the notes read back
  src/store/notifications.rs         its candidates, claims (`fanout`) and `notifications`
  src/operator.rs                    what a signed-in user does and reads, as journaled events
  src/experiment.rs                  the experiments listed, changed by an admin (journaled), and
                                     what a landing is answered; the link to PostHog's funnel
  src/capture.rs                     the PostHog outbox sent in batches, retried, given up; the
                                     Capturer port
  src/place.rs                       a place's settings changed (optimistic concurrency, revert,
                                     withdraw) and what a site is answered
  src/pricing.rs                     a brand's pricing saved or removed (optimistic concurrency),
                                     the preview, and what a site is answered
  src/booking.rs                     operators' slots, the providers' seam (PushSource,
                                     PullSource), matching, the leased pull
  src/calendar.rs                    calendars and workers changed, the slots, a native request's
                                     worker, an operator's assign, a worker's jobs, lapsed holds
  src/routing.rs                     who of a calendar is eligible, the records from leads and
                                     payments; the standing, the preview and a worker's picks
  src/store/routing.rs               the counted assignments, routing_picks
  src/store/users.rs                 who the assertions said each user is (name, email), as last
                                     seen: what the reads name an operator by
  src/deposit.rs                     a held slot's deposit: the pay token, a payment journaled and
                                     what became of its slot (booked, given back, refunded)
  src/invoices.rs                    invoices issued through banking, mirrored, confirmed
  src/live.rs                        the in-process bus of the tables each committed write touched
                                     (see "The change feed")
  src/testing.rs                     (feature `testing`) throwaway SQLite files, batches, the
                                     conductor's assertions under a test key
  migrations/                        the schema: the init (`reporting_*` views and the
                                     journal's append-only triggers included), then one file
                                     per change, each with its `down`
crates/panel_server/                 the `sites_panel` binary: CLI and HTTP, thin over `Panel`
  src/http.rs                        the router: what each path takes, its bounds; the /api/v1
                                     route table (`ev_lib::api::Route`, each row's `sa_auth::Gate`)
                                     and its document; ingest's source assertion
  src/api.rs                         the operator API: JSON over the engine's `operator` module;
                                     the refusal codes (`Code`) and the caller (`Caller`)
  src/views.rs                       where a person can be on the pages (`ev_lib::views`): each
                                     view's path, query, permission and nav key; the document's
                                     `x-views`, the front end's `VIEWS`
  src/conductor.rs                   sa_wire::feeds: the change feed, the notes, the receipts;
                                     the fan-out's schedule
  src/places.rs                      a place's settings: the editor's routes, and the sites'
                                     GET /api/internal/…
  src/pricing.rs                     a brand's pricing: the editor's routes, the preview, and
                                     the sites' GET /api/internal/brands/{brand}/pricing
  src/experiments.rs                 /api/v1/experiments and the sites' GET
                                     /api/internal/brands/{brand}/experiments
  src/capture.rs                     PostHog's capture API (reqwest) and the sender in `serve`
  src/booking.rs                     /api/v1 booking routes, POST /api/hooks/booking/…
  src/calendars.rs                   /api/v1 calendars, workers, appointments, assign, jobs; the
                                     sites' GET …/slots; the lapsed holds' pass
  src/stripe.rs                      Stripe Checkout (reqwest): the pay link, the pay redirect, the
                                     paid page, the signed webhook, refunds
  src/google_calendar.rs             the google_calendar pull adapter (reqwest), its schedule,
                                     the CLI's OAuth consent
  src/invoices.rs, scope_ledger.rs   /api/v1/invoices; banking's ScopeLedger over mTLS
  src/settings.rs                    the environment (ev_lib `settings!`)
  src/testing.rs                     (feature `testing`) the router called as the conductor calls it
crates/panel_gen/                    `nix run .#gen` (ev_lib `ts_gen`), committed, re-run by the
                                     pre-commit hook: /api/v1's openapi.json (and its schema.ts),
                                     VIEWS, what no wire type says (frontend/**/generated.ts: the
                                     contact SLA, the booking actions per status), and the
                                     generated half of ts/sites-contract (panel_core's shapes and
                                     the protos as protojson)
ts/sites-contract/                   @evinvest/sites-contract (npm): the contract's one TS form
                                     — what the sites build against, the front end imports by
                                     path; released by an `@evinvest/sites-contract-v*` tag;
                                     `./checks` (its own subpath, so no page bundles it):
                                     panel_checks' wasm, `await ready()` then the checks
sa_auth (the conductor's crate)      the `sa` permissions and the assertion: verified here
sa_wire (the conductor's crate)      what both sides name alike: BrandId and its slug, the feeds'
                                     paths and pages
frontend/                            the `mfe-sites` bundle: <mfe-sites-panel> (the page, routes
                                     under `base`) and <mfe-sites-nav> (the conductor's Sites
                                     dropdown); `npm run build` → dist/ (PANEL_MFE_DIR); the
                                     element API (attributes, window events, routes) in its README
  src/app/                           defineElement, the /me gate, a screen per view (a lazy chunk
                                     per screen)
  src/shared/api/                    `api()`: @evinvest/api over the committed openapi.json; reads
                                     follow their `x-sa-reads` over the host's relayed socket
                                     (ev:live, ev:live-status)
  src/shared/lib/router.ts           one location for both elements under `base`, read and
                                     written as VIEWS' views (@evinvest/views)
```

## The contract with the sites

What a landing reads from the panel and what it sends it — a brand's price list and its
pricing, a place's live settings (its booking included), the experiments' overrides, phone
numbers, and every ingest event a site writes — has one source here and one TS form:

```text
panel_core + contracts/proto/sa/v1 ── panel_gen ──▶ ts/sites-contract/src/generated
                                                    shapes, vocabularies, limits, the wire
panel_core's checks ── panel_checks, wasm ─────────▶ ts/sites-contract/src/checks (./checks)
                                                    the place, pricing and booking checks
panel_core's arithmetic ◀─ contracts/vectors ─▶ ts/sites-contract/src/*.ts
                                                    priceOf and the builders, again in TS
@evinvest/sites-contract ──npm──▶ sites-tools ──▶ the brands
                         ──path─▶ frontend/
```

- **Shapes once, the checks once, `priceOf` and the builders twice.** A type, a vocabulary, a
  limit, a protojson message is written in Rust (or a proto) and generated. The checks of a
  place's settings, a pricing model and a booking config are `panel_core`'s, compiled to wasm
  (`@evinvest/sites-contract/checks`: the editor and the sites' servers, never a page). What a
  page runs itself — `priceOf` on its first paint, a phone number, the ingest builders — exists
  exactly twice, in `panel_core` and in the package's TS, and both suites read the same vector
  files in place. An override's validity is what the landings' `applyOverrides` takes: its TS
  form is `@evinvest/experiments`', re-exported by the package.
- **Problems are codes.** A check answers `{path, code}` (`PRICING_CODES`, `BOOKING_CODES`,
  `PLACE_CODES`): a site logs them, the editor says each in its own words; the Rust also keeps
  an English `why` for the CLI and a 422's text.
- **A site builds no event by hand.** sites-tools sends `lead.created`, `booking.requested`,
  `experiments.declared` and `brand.declared` through the package's `siteEvent`: the envelope in protojson's
  camelCase, `properties` in the protos' snake_case (kept as sent by `wire::decode`).

## Ingest → journal → projections

```text
conductor: headers, the window, the key, its HMAC over the body (docs/BOT-API.md)   else 401 there
POST /api/ingest/v1/events        at most 32 at once (else 503), 30 s in all (else 408)
  │ an x-sa-assertion                                                       else 401, body unread
  │ body read: ≤ 4 MiB within 10 s                                          else 413 / 408
  │ the assertion: the conductor's, for this method and path, a Source over this body's digest,
  │ a kind a key is issued for, brands that are brand ids → KeyGrant      else 401
  │ body → {"events": [1..500]}                                             else 400
  ▼
each event on its own ─ decode (protojson) ─ envelope checks ─ key may write this kind and brand?
  │                                                                        no → rejected{reason}
  ▼
registry: type@version known?
  ├─ no  → journal, status unregistered                                   → accepted (not projected)
  ├─ yes, properties or subject wrong                                     → rejected{reason}
  └─ yes → one transaction:
             INSERT events … ON CONFLICT (id) DO NOTHING
               ├─ id taken, same content                                  → duplicate
               ├─ id taken, other content                                 → rejected
               └─ new: a call / payment row; its lead or its brand's experiments
                  recomputed; a PostHog outbox row for a lead event         → accepted
```

The conductor passes the answer back as it is. A bot (source kind `bot`) also looks a lead up
by its messenger ref: `GET /api/ingest/v1/leads/by-ref/{brand}/{ref}`, its assertion over an
empty body (the conductor's MAC covered `GET <path?query>`) — see [BOT-API.md](BOT-API.md) and
[Messenger leads](#messenger-leads).

## The conductor's assertion

`x-sa-assertion` (`sa_auth`): Ed25519 under the conductor's key (`PANEL_ASSERTION_KEYS`, several
while one rotates), `aud` sites, the method and the path as asked (no query), alive 60 s, and a
principal:

```text
User{sub, email, name, permissions}   /api/v1/*        permissions: the caller's sa:sites:* only;
                                                        sub a UUID, the Actor of what they write
Source{key_id, kind, brands, digest}  /api/ingest/v1/* the body's SHA-256; the KeyGrant
Conductor                             /api/conductor/*, GET /api/v1/openapi.json
```

Anything else on those routes — none, another key, another service, request or body, an
expired one, another principal — is `401 {"code": "unauthenticated", "error": …}`, its reason
logged. `/api/internal/*`, `/api/hooks/*`, `/mfe/*` and `/health` take none. Each `/api/v1` row
names the one permission its gate checks (`sa_auth::Gate`, the operation's `x-permission`): a
read `sa:sites:work:read` or `sa:sites:analysis:read`, a write the action's own
(`sa:sites:work:leads:edit`, `…:places:edit`, `…:pricing:edit`, `…:invoices:create`,
`sa:sites:analysis:experiments:edit`), `/me` none; without it, `403 forbidden`.
`sa:sites:work:pii:see` decides what a lead read shows. How fresh a permission is, CSRF, and the
session are the conductor's. `http::api_routes` is the table the router and the document are
built from.

## The operator API, `/api/v1`

JSON; timestamps RFC 3339, money in minor units (|amount| ≤ 10^10, currency one of EUR,
USD, GBP, AUD — checked here, not in the registry, so a rebuild never re-judges old events),
refusals `{code, error}`: `code` one of the operation's `x-errors` (its gate's, its extractors'
and `api::Code`, one status per word), `error` for a person. Writes journal an event of kind
`panel` (manual), so they go through the same registry and projections as ingest.

`POST /leads`, `…/stage` and `…/payments` take an optional `Idempotency-Key` header (1–128
visible ASCII), `…/no_answer` a required one. The event id is then derived from (user, action, lead, key) — shaped as a
UUIDv7, its time field hash — and so is a new lead's id: a retry finds the first attempt in
the journal and is answered `200` with the same body, journaling nothing. Without the key,
every request is a new event (`201`).

What each operation takes and answers, and why it refuses, is its handler's: its signature is
the schema and its `///` the description of `GET /openapi.json`, the OpenAPI document built at
boot from `http::api_routes` (`ev_lib::api`), each operation's `x-permission` the permission that
opens it and `x-errors` the codes it refuses with. It is served beside the table, not in it
(`ev_lib::api::serve`, to a user or the conductor's own assertion, `ETag`, 304 to
`If-None-Match`). An id
in a path that is not one names nothing: 404. The operations, held to the table by
`tests/operations.rs`:

```text
GET    /me
GET    /leads
POST   /leads
GET    /leads/counts
GET    /leads/{brand}/{lead}
POST   /leads/{brand}/{lead}/{stage,messaged,no_answer,payments,booking}
POST   /leads/{brand}/{lead}/calls/attempt
POST   /leads/{brand}/{lead}/calls/{attempt}/outcome
POST   /leads/{brand}/{lead}/booking/{status,assign,hold,no_show}
GET    /leads/{brand}/{lead}/photos/{photo}
GET    /bookings/unmatched
POST   /bookings/{id}/attach
POST   /bookings/google_calendar/{brand}/consent
GET    /bookings/google_calendar/callback
GET    /funnel
GET    /closers
GET    /places
POST   /places
GET    /places/{brand}/{slug}/settings
PUT    /places/{brand}/{slug}/settings
GET    /places/{brand}/{slug}/settings/history
POST   /places/{brand}/{slug}/settings/revert/{id}
POST   /places/{brand}/{slug}/{withdraw,restore}
PUT    /places/{brand}/{slug}/gmb
GET    /gmbs
GET    /calendars
POST   /calendars
GET    /calendars/{id}
PUT    /calendars/{id}
DELETE /calendars/{id}
GET    /calendars/{id}/{history,appointments,slots}
GET    /calendars/{id}/appointments/{brand}/{lead}/free
GET    /calendars/{id}/routing
GET    /calendars/{id}/routing/preview
GET    /calendars/{id}/routing/workers/{worker}
PUT    /calendars/{id}/workers/{worker}
PUT    /calendars/{id}/workers/{worker}/commission
GET    /coverage
GET    /workers
POST   /workers
GET    /workers/{id}
PUT    /workers/{id}
GET    /jobs
GET    /jobs/me
POST   /jobs/{brand}/{lead}/{status,progress,called,photos,payment}
GET    /jobs/{brand}/{lead}/photos/{photo}
GET    /pricing
GET    /pricing/{brand}
PUT    /pricing/{brand}
PUT    /pricing/{brand}/locales
DELETE /pricing/{brand}
POST   /pricing/{brand}/preview
GET    /pricing/{brand}/changes
GET    /experiments
PUT    /experiments/{brand}/{key}
GET    /invoices
POST   /invoices
GET    /invoices/{id}
```

`gmb` is the conductor's selection of GMBs (`3,7`; empty selects none; absent narrows nothing):
only the leads, funnel and places of places linked to one of them (`places.gmb_id`).

The funnel counts the leads that came in (were created) within the window, and `Paid` —
`{currency, billed, commission, count}` in minor units, one per currency, never converted —
sums the payments of those same leads, whenever they were paid; so a slice's money and its
`paid` step are about the same leads.

`/closers` reads the same leads by who contacted each first: the writer of its first registered
`lead.contacted` (a `panel` source is the user's sub), whoever moved it on; one contacted outside
the panel is nobody's. Per person: the time from creation to that contact (median, p90 by
nearest rank, the share under 60 s) and of their leads the quoted and won.

**Stages 3–4 (visits, intents) and the experiments' numbers are PostHog's**, looked at there:
the panel does not count them again (owner, 2026-10-04). It sends PostHog the leads' life after
the form instead ([PostHog](#posthog)), so the funnel from a visit to a payment is one funnel
there.
`posthog_url` opens it (`PosthogProject::funnel_url`): `location_page_view` → `sa_lead_created` →
`sa_lead_contacted` → `sa_job_won` → `sa_payment_received` over the same days, within 90 days of
the visit, filtered by `brand_id`, or broken down by it without `brand`. Null without
`POSTHOG_PROJECT_ID`.

`Lead` is the projection row (`stage`, the time of each stage, `manual`, `lost_reason`,
`suspect` — null, `"rate_limited"` or `"too_fast"`, see [Suspect leads](#suspect-leads) —,
`flow`, `quoted_cents`, `pricing_valid_from`, `estimate_inputs` — see [Flows and
prices](#flows-and-prices) —, …)
plus `sla` while it waits for its first contact — `{waiting_since, waiting_seconds,
overdue}`, overdue after 30 minutes — and `pii` (the customer's name, phone, need) for a caller
holding `sa:sites:work:pii:see`. A share is `{n, of, percent, small_sample}`; `percent` is null while `of`
is under `min_sample` (§10.1), so the front end can only draw "n of of".

## Suspect leads

A landing's antispam sorts what its form receives three ways. A submission the honeypot
caught is a bot: the landing drops it and the panel never hears of it. One that is plausible
but doubtful is sent as an ordinary `lead.created` with `properties.suspect` set — it may be a
person, so it is kept rather than lost:

```text
suspect absent    an ordinary lead
"rate_limited"    the visitor's address sent more than the landing allows in its window
"too_fast"        the form came back sooner after it was shown than a person types
anything else     the event is rejected, like any word outside a closed vocabulary
```

The field is an extension of `LeadCreatedV1` (optional, `type_version` stays 1). A build
before it knows no such field and rejects an event carrying one, so the landings send it only
once the panel that takes it is live. The mark is the counted creation's (the first
journaled), so a later clean `lead.created` does not clear it, and progress does not either:
a suspect lead that is called and won is still one the antispam doubted.

Where it shows: `leads.suspect` (`TEXT`, NULL or one of the two words by CHECK), recomputed
like every column of the row, so the rebuild restores it from the journal; `suspect` on
`Lead` in `/api/v1` and the `suspect=only|exclude` filter of `GET /leads`; told on the change
feed like any new lead. `reporting_leads` carries the column; `reporting_funnel_daily`
still counts a suspect lead in `leads` and every stage it reaches, and counts it apart in
`suspect`, so a report that wants them out subtracts. A note tells of one under `new_lead`,
headed as suspect with its reason and with the usual buttons, and none reminds of it past the
contact SLA: nobody promised to call it back within 30 minutes.

## Flows and prices

A landing offers each need through one of three flows (FORM-VARIANTS-SPEC, lib#178): `quote`
(the customer asks for a price), `estimate` (a price computed from enum choices the visitor
made — zone, bedrooms, frequency, …) or `fixed` (a fixed price for a well-defined job). The
landing's server computes the price itself and says, in `lead.created`'s properties, what it
showed:

```text
flow                quote | estimate | fixed; absent: a landing from before the flows
quoted_cents        int64 ≥ 0, integer cents EUR TTC (no currency field yet)       ┐ both, exactly when
pricing_valid_from  RFC 3339 full-date, the day the pricing model took effect     ┘ flow is estimate|fixed
estimate_inputs     {input id: value id}, slugs of 1–40 [a-z0-9_-], ≤ 12 pairs; only with estimate
```

Anything else is rejected like any word outside a closed vocabulary: a price with `quote` or
no flow, a priced flow without both fields, one of the two alone, inputs with another flow, a
key or value not a slug (never free text: they sit in the clear), 13 pairs, a date that is
not a real day. The fields extend `LeadCreatedV1` (optional, `type_version` stays 1); a build
before them rejects an event carrying one.

Like `suspect`, they are the counted creation's (the first journaled): a later `lead.created`
saying nothing does not clear them. Where they show: `leads.flow`, `quoted_cents`,
`pricing_valid_from` (`TEXT`, a real day by CHECK) and `estimate_inputs` (JSON object), NULL
when the lead said nothing, rebuilt from the journal like every column; the same four on `Lead`
in `/api/v1` (null when absent) and the `flow=` filter of `GET /leads`. `reporting_leads`
carries the four; `reporting_funnel_daily` counts the `estimate` and `fixed` leads apart.

## Messenger leads

MESSENGER-CHANNELS-SPEC §3. A landing's messenger variants let the customer write on WhatsApp
(our prefilled message, ending `Réf. AQ-7K3F`) or open the brand's Telegram bot
(`t.me/<bot>?start=AQ-7K3F`) instead of leaving a phone number; a bot or an auto-responder may
start a lead from a conversation of its own.

```text
lead.created     channel += whatsapp | telegram; message_ref (optional): the ref the landing made,
                 ^[A-Z]{2,4}-[0-9A-HJKMNP-TV-Z]{4,8}$, not PII, not unique
lead.messaged@1  {channel: whatsapp|telegram, message_ref?}: the customer actually wrote. Writers
                 bot | panel (a landing only knows a link was opened). Subject: the lead, or
                 none and a ref → the brand's newest lead carrying it, looked up under the
                 journal's write lock and journaled as the event's lead_id (so a rebuild, when a
                 newer lead may carry the ref, does not look again; the content MAC is of the
                 event as sent, so a resend is a duplicate); no such lead yet → deferred
                 "unknown_ref: …" (409 + Retry-After, not journaled; the bot sends it again);
                 resolved by ref, it takes the lead's location when it named none. A leadId
                 with no lead yet: deferred "unknown_lead: …" the same way, never a phantom lead
source kind bot  a key per bot (issued at the conductor): lead.created with a messenger's
                 channel only, lead.messaged, and the lookup by ref (the only kind that may)
```

On the lead: `leads.message_ref` (the counted creation's, indexed with the brand),
`messaged_at` and `messaged_channel` (the first message, both or neither); a message moves no
stage. `/api/v1` `Lead` carries `channel`, `message_ref`, `messaged_at`, `messaged_channel`;
`GET /leads` filters on `channel=` and `message_ref=`; an operator takes a messenger lead in by
hand (`POST /leads {channel}`) and says a customer wrote (`POST …/messaged`).
`reporting_leads` carries the three columns, `reporting_funnel_daily` counts `messaged`.
PostHog is told `sa_lead_messaged {channel}` once per lead, for the first message the panel
journaled, never the ref. An operator's `POST …/messaged` on a lead that has a message already
journals nothing and answers `200` with that message's id.

The place's `telegram` (its bot's username) and `messengers` (kill switches) are place
settings, below.

## The conductor's feeds, `/api/conductor`

### The change feed

The conductor's one live socket per screen is told when what it read may have changed; the hint
comes from here, the data always from `/api/v1` under its checks.

```text
GET sa_wire::feeds::CHANGES    application/x-ndjson of sa_wire::feeds::Line, open until the
                               process stops (sa_wire::feeds::changes)
  {"type":"resync"}            first on every connection, and when the reader fell 1024 behind
  {"type":"changed","topic"}   sites.<table>: a table a committed write touched
  {"type":"ping"}              every 25 s: a quiet feed is told from a dead one
```

- **A topic is a table.** The store's pool (`ev_lib::sqlite::pool`) tells each table a
  committed write touched, once its connection goes back to the pool, whoever wrote it: ingest,
  the operator API, an admin, the booking pull, the invoices' confirmation, the fan-out, a
  migration. A rolled-back write tells nothing; a write found at prepare is told even when it
  matched no row. Every `/api/v1` GET answers `x-sa-reads: <its tables>`, so a screen re-reads
  only what a change may have touched. No topic names a brand, a row or a permission: the
  conductor tells every signed-in socket, and the data stays behind `/api/v1`'s checks.
- **Background passes write only what is due** (the fan-out's prune looks first, the invoices'
  cursor is written when it moved), so a quiet panel is a quiet feed.
- **The bus is in-process** (`tokio::sync::broadcast`, one pod). Publishing never waits and
  never fails a write. A command run in another process (`sites_panel rebuild-projections`) is
  not on the feed: the screens find it at their next read.
- **Shutdown** ends the feed first (`Bus::going_away`): an open response would hold the
  graceful shutdown forever.
- **Not told:** time passing. A lead becomes overdue (`sla`) with no write; the screens keep
  their own clock for it.

### Notifications

What the conductor's alerts tell of the sites. The fan-out here finds what is due; who gets
it, the rules' toggles, delivery, pacing, retries and the buttons' callback data are the
conductor's.

```text
fan-out (2 s)    new leads (their counted creation ≤ 1 h old, still `created`; a suspect one
                 headed "Suspect lead (antispam: …)"), leads still never contacted at each step of
                 `sa_alerts::LEAD_STEPS` (1, 3, 10, 30 min; until 6.5 h; suspect ones not; the
                 claim climbs the steps, a late pass tells the latest alone, its event derived of
                 the creation and the step), leads told new that no longer wait (`lead_taken`,
                 ≤ 24 h, settling the creation's and each step's event, its first line naming who
                 took it), a slot given to a signed-in worker, moved or canceled (`job`, ≤ 6 h,
                 `person` their sub; a slot given to another tells the worker who had it too,
                 one claim for both, theirs derived of the event), a booked job's worker
                 late (`job_late`, `BookingState::late`, started ≤ 12 h ago; event derived of
                 the lead and when they were due, so a new ETA may tell again), a no-show
                 (`no_show`, ≤ 6 h, its deposit to decide), payments (≤ 24 h), bookings made, moved or
                 canceled (≤ 6 h; "… без заявки" for one without a lead), invoices paid
                 (`paid_at`) or cancelled / expired (`settled_at`, ≤ 24 h; `invoice_paid`,
                 `invoice_lost`; event = the invoice's id), a brand's calendar lost
                 (`calendar_lost`, below)
                 → `fanout` claims (rule, event) once and, in the same transaction, appends
                 one note to `notifications`
GET /api/conductor/notifications?after=<seq>&limit=<1..500>
                 `sa_alerts::NotePage` {notes: [{seq, rule, event_id, created_at, text,
                  text_pii | null, skip_user | null, buttons, gmbs, tier?, link?, step?, settles?, person?}], next}: the notes
                  after `after`, oldest first, each passing `Note::check` against sites' feed
```

- **`seq`** is AUTOINCREMENT under the one writer, so it grows in commit order and is never
  handed out twice: a cursor never skips a note. Notes are kept 24 h, claims 7 days.
- **Texts** are Telegram's: `{text, entities: [{type: "code", offset, length}]}`, offsets in
  UTF-16 units, sent with no parse mode. `text` carries no PII; `text_pii` (brand, location,
  name, need, phone) is there when the lead left any, for the conductor to send only to holders
  of `sa:sites:work:pii:see`. What a customer typed is put on one line (control characters,
  line separators and bidi marks become spaces), bounded (name 80, need 500, phone 40 of
  digits and `+()-`, the message 3 500), and the name and need are `code` entities — so nothing
  is markup, no link is made of it, and no line of it can read as one of ours ("Взял: …").
  Both are sealed under `PANEL_DATA_KEY`, the rule and the event bound.
- **`tier`**, a new lead's: what its customer answered (`urgency`, an extra of a landing's form:
  `today` urgent, `week` important, `compare` and `later` info), a suspect one info; else the
  rule's. **`link`**: the lead on our pages as the conductor mounts them, `/sites`; the invoices'
  page for the invoice rules, the brand's place for `calendar_lost`. **`gmbs`**:
  the one whose landing the lead's place is, read as the notes are.
- **`skip_user`**: whoever typed the lead in, set or closed the slot, or took the lead, knows of it already.
- **Buttons** (lead notes): `{id, label, pressed, call: {operation, path, body}, leaves}`, the
  operation by its id in the table (`op_id`) and the path by its parameters (`{brand, lead}`).
  "Взял" is `move_lead {stage: contacted}`, "Не дозвонился" `no_answer`; the conductor resolves
  the operation in its catalog and calls it as the user who pressed, with `Idempotency-Key:
  alert/<its note>/<user>/<button id>`, so a press repeated records nothing twice.
- **Every locale.** Each text, label and pressed line is one per `sa_alerts::Locale` (`{en, ru}`):
  the conductor reads each to its reader in theirs, so a note is rendered here once in each.

### Each key's last receipt

`GET /api/conductor/internal-reads` → `sa_wire::feeds::InternalReads` (`{since, reads: {<brand>:
{locations, pricing, experiments}}}`, null for one not read since): the last `/api/internal` read per brand and endpoint, kept in memory
only (`conductor::InternalReads`, nothing written on the read path, so it restarts empty; `since`
says from when). At most 256 brands: past that a new brand is not recorded and none is evicted, so
an unauthenticated caller cannot push the real ones out. The router mounts `/api/internal` from
the same constant `--print-provided-paths` prints, which `checks.contract-provides` holds to the
contract's `provides.internal`.

`GET /api/conductor/sources/received` → `{<key_id>: <RFC 3339>}`: when each key the journal
names last had an event received (`max(events.received_at)`); the conductor's "source silent".

### Which place a GMB is the landing of

`GET /api/conductor/places` → `{places: [{gmb_id, brand, slug}]}`: every place with a `gmb_id`
but the withdrawn; the conductor's review kit mints a GMB's QR (`<brand>/avis/<slug>`) from it.

### Jobs

`GET /api/conductor/jobs?after&limit` → `sa_wire::feeds::JobPage`: a lead whose job has or had a
worker, once, at its latest: its GBP, its worker and their sub, status, slot, when done. No PII.
`leads.job_seq` moves a lead to the feed's end each time its worker, status or slot changes, and
each of a worker's leads when they first sign in; `feed_seqs` keeps the count across rebuilds.

## Place settings

A landing bakes its places into its build and lays over each, field by field, what the
panel answers for it (sites-tools' `createPlaceSource`, `PlaceLive`): `phone`, `whatsapp`
(E.164), `telegram` (the place's bot, its username without the `@`:
`^[A-Za-z][A-Za-z0-9_]{1,28}[Bb][Oo][Tt]$`, 5–32 characters ending in bot), `messengers` (`{whatsapp?: bool, telegram?: bool}`, the
landing's messenger buttons switched off; absent is on, another key refused as
`messengers.<key>`), `hours` (`[{days, opens, closes}]`), `serviceArea` (`[{name, postalCodes}]`: a commune and its codes, none while not known), and for
storefronts `address`, `geo`, `storefrontPhoto` (https), `landmark` (a text per locale),
`rating`, `reviewUrl` (an https link on `g.page` or `search.google.com`). Hours are the place's local time, Europe/Paris for every place in v1 (no
time zone per place). A site fetches every 10 minutes at most, times out after 3 s, and keeps its baked
place on a 5xx or no answer; a JSON 404 is a place withdrawn, and the site 404s it.

```text
GET  /api/internal/brands/{brand}/locations/{slug}?locale   no assertion; ≤ 32 at once, 3 s
       200 the settings, only the fields set; {} for none, for a place the panel does not
       know, and for a brand or slug that cannot name one — never a 404 for those, or an
       empty database would take the sites down
       404 {"error": "not_found"}: only a place an admin withdrew
```

Under `/api/v1` (Work, writes `sa:sites:work:places:edit`): a place's settings read, replaced
whole (`expected_updated_at` checked: optimistic concurrency), its history, a revert, withdraw
and restore, a hand registration, its GMB link, and `GET /gmbs`.

- **A place says which GMB it is the landing of** (`places.gmb_id`, the conductor's `gmbs.id`,
  held as opaque; unique among places, nullable). Not journaled in `place_changes` (that holds
  settings); the change is published as `places`.

- **One rule per field, two readings.** `PlaceLive::check` (the package's `checkPlaceLive`,
  compiled; `contracts/vectors/place.json`): a phone is E.164, hours close after they
  open (a night across midnight is two rows), a day once per row, texts trimmed and one line. A
  site drops a field that breaks one, so a page never fails on it; the panel names it in a 422,
  so the editor sees why. A site also keeps a landmark only when it has every locale it
  speaks, which the panel does not know.
- **A change is one write transaction**: the current settings read under the write lock,
  `expected_updated_at` compared, the new ones written, the change journaled
  (`place_changes`: before, after, who — the user's email and id — and
  when). `updated_at` only grows, a microsecond at least per change, so two edits never share
  a token. A change that changes nothing writes nothing.
- **History is append-only, places never deleted**: triggers refuse any UPDATE or DELETE of
  `place_changes`, a DELETE of `places` or `place_settings` (cleared is `{}`), and any UPDATE
  of `places` but `withdrawn` and `gmb_id`.

## Pricing

A landing prices its `estimate` and `fixed` needs by a brand's price list (`PricingModel`,
FORM-VARIANTS-SPEC, lib#178), baked into its build and replaced by what the panel answers for
the brand (sites-tools' `createPricingSource`: every 10 minutes at most, 3 s, the baked model
on any failure or on a model it refuses). Its shape, rules and arithmetic are normative in
`contracts/vectors/pricing/README.md` (format 1, EUR TTC, integer cents, basis points, every
intermediate product rounded half up to the cent, the total to `roundToCents`, then
`minimumCents`; a `fixed` need as is): `panel_core::pricing` (the package's
`checkPricingModel`, compiled) and the package's `priceOf` are held to its vectors.

- **A brand's locales.** Every input's and option's label must be in each locale the brand's
  sites speak, or a site refuses the whole model; the panel refuses to save one
  (`labelMissing`, `contracts/vectors/pricing/locales.json`). The locales are `fr,en` unless set
  (`PUT /api/v1/pricing/{brand}/locales`, `brand_locales`); a model saved before a locale was
  added is kept for the editor but not served (`{}`) until saved with the labels.
- **Problems.** A refusal names the first problem by its path from the model's root and its
  code (`PRICING_CODES`): `needs.standard.inputs[2]` `noInput`, `inputs[0].options[1].labels.en`
  `labelMissing`. JSON objects are read sorted here and in insertion order in TS, so with
  several problems the first named may differ; which there are never does. Saved, a model is
  stored in its wire shape (its maps' keys sorted).

```text
GET    /api/internal/brands/{brand}/pricing?locale   no assertion; with the locations' read ≤ 32
       at once (shed: `{}`), 2.5 s (then `{}`); `locale` ignored, every locale's labels sent
       200 the model; {} for none, for a brand id that cannot be one, for a model the brand's
       locales no longer pass, and on any failure of the store (logged) — never a 404 or 5xx
```

Under `/api/v1` (Work, saving and removing `sa:sites:work:pricing:edit`): every brand's
pricing, one brand's, its changes, a save or a removal (`expected_updated_at` checked: 409
`stale`, the editor reads the brand again), and the preview of a draft.

- **A change is one write transaction**, as a place's: the current model and the brand's
  locales read under the write lock, `expected_updated_at` compared, the model checked and
  written, the change journaled (`pricing_changes`: before, after — NULL for none —, who, when).
  A removal keeps the row with `model` NULL and its own `updated_at`, which the next save names;
  `updated_at` only grows, a microsecond at least per change. Saving the model there is, or
  removing none, writes nothing and tells nobody.
- **Append-only**: triggers refuse any UPDATE or DELETE of `pricing_changes` and a DELETE of
  `pricing`.

## Experiments

A landing's experiments live in its code (`@evinvest/experiments`); the panel holds them as
configuration — what each brand runs, and an admin's kill switch, weights and holdout over it.
Exposures, leads and their comparison are PostHog's: each experiment links to its funnel there.

```text
experiments.declared@1   the landing at every start (kind site, its key; a new id each time),
                         subject the brand alone: [{key [a-z0-9_]{1,64}, variants 2–32 unique
                         [a-z0-9_-]{1,32} (the first the control), weights one per variant ≥ 0
                         summing > 0, enabled, holdout? [0, 1), summary? ≤ 200}], ≤ 64, a key once
experiment.configured@1  an admin in the panel (kind panel, source.id the admin's id or cli),
                         subject the brand alone: {key, enabled?, weights?, holdout?, reset: [field], by —
                         the admin's email, else their id, as a place's history names them} — a
                         patch: a field absent left, named in reset put back to the declaration
```

Both are folded per brand (`panel_core::experiment::fold`, by `(occurred_at, id)`, so arrival
order does not matter) into `experiments`, recomputed in the transaction that journals either and
by the rebuild. The latest declaration is the brand's: an experiment it does not name is
`retired` — listed, never changed, never sent to a site. An override is kept as set; a field of
it is applied only while valid against the latest declaration, by the landings' own rules
(`applyOverrides`): weights as many as the variants, each ≥ 0, sum > 0; holdout in [0, 1);
enabled a boolean. So `effective` is what the landings run even after a declaration changed the
variants under an admin's weights. `weights_changed_at` is the last time the effective weights
changed, by a declaration or an admin.

`GET /api/v1/experiments` (Analysis) lists them, declared, overridden and in effect; `PUT
/api/v1/experiments/{brand}/{key}` (`sa:sites:analysis:experiments:edit`) sets or puts back an
override field.

```text
GET /api/internal/brands/{brand}/experiments   no assertion, with the places' and pricing's reads
     ≤ 32 at once (shed: no overrides), 2.5 s (then none)
     200 {experiments: {key: {enabled?, weights?, holdout?}}}: the valid override fields of the
     current experiments; {experiments: {}} for none, an unknown brand, a brand id that cannot be
     one, any failure — never a 404 or 5xx
```

`posthog_url` is `{POSTHOG_APP_HOST}/project/{POSTHOG_PROJECT_ID}/insights/new#q=<query>`: an
`InsightVizNode` with a `FunnelsQuery` `experiment_exposed` → `experiment_lead`, event properties
`experiment = key`, `brand_id = brand`, `forced` not `true`, broken down by `variant`, from
`weights_changed_at` or the first declaration. Null without `POSTHOG_PROJECT_ID`.

## PostHog

The panel tells PostHog what happens to a lead after the form, so a visit and its payment are one
funnel there (`panel_core::analytics`):

```text
queued       Panel::journal, in the event's own transaction, when POSTHOG_PROJECT_API_KEY is
             set: a new lead.created (the one that counts), lead.messaged, lead.contacted, lead.quoted,
             job.won, lead.lost, job.completed, payment.received, call.logged, every booking.*
             → posthog_outbox
             never: the rebuild (it projects without passing there), a duplicate, a second
             lead.created, call.attempted, what names no lead (a provider's booking.created or
             booking.canceled no lead was matched to)
event        sa_ + the type, dots made underscores (sa_lead_created, sa_payment_received, …);
             booking.status_changed is sa_booking_closed
uuid         the journal's event id: PostHog deduplicates a resend
timestamp    occurred_at
distinct_id  the lead's analytics_id (lead.created's, the landing beacon's distinct_id), else
             sa-lead:<brand>:<lead>
properties   brand_id, location_id, manual; channel, flow, quoted_cents, suspect (created);
             channel (messaged, contacted); amount_cents, currency (quoted); reason (lost — the slug,
             never the note); billed_cents, commission_cents, currency (paid); outcome (call);
             provider, preferred_date, preferred_part (booking requested); provider, match,
             lead_time_hours (booking created: start_at − booked_at, else − occurred_at);
             provider (canceled); lead_time_hours (set); closed (closed); provider, match =
             manual (attached); nothing more (cleared).
             No PII: no need, name, phone, note, attendee; no external_ref, version or slot
sent (5 s)   ≤ 100 due rows → POST {POSTHOG_HOST}/batch/ → deleted; 5xx, 429, no answer: each
             row again from 10 s, doubling to 15 min; another 4xx: a batch is retried row by
             row, a row refused alone dropped (warned); a row failing for 7 days dropped (warned)
```

Without `POSTHOG_PROJECT_API_KEY` nothing is queued and nothing sent; `serve` warns and starts.
The key is the project's `phc_` key — public like the landings' — not a personal one (`phx_` is
refused at boot). A booking's slot is told as `lead_time_hours` alone: its weekday and part of
the day would need the place's time zone, which a fact does not carry.

## Invoices

An operator asks a customer to pay in USDT through banking: the panel issues an invoice in
banking's scope `sa` (`scope.v1.InvoiceService`, protos vendored in `contracts/proto/scope`)
and opens its pay page on evinvest.ltd for the customer. Banking is the authority; the
`invoices` table mirrors what it last said (`panel::invoices`, `panel_server::scope_ledger`).

`POST /api/v1/invoices` (`sa:sites:work:invoices:create`, Idempotency-Key required) stores the
row `creating` with the terms, then asks banking (OpenAccount `sa:invoices` once, CreateInvoice
under a key derived from the row, subject_ref sa_invoice:<row id>); `GET /api/v1/invoices`
reads the rows; `GET /api/v1/invoices/{id}` asks banking (GetInvoice) unless final. A row that
turns cancelled or expired keeps when (`settled_at`); the notes tell of it, and of a paid one,
within a day (Notifications), never of what ended before `settled_at` was kept.

```text
confirm (15 s)             MoneyEvents.Pull after the stored cursor: INVOICE_PAID marks the
                           invoice paid once (the event id is stored on it), CANCELLED and
                           EXPIRED end it; the cursor moves in the same transaction
```

**Paying in the page.** Each open row mounts banking's `<mfe-banking-pay-invoice invoice
scope="sa" actions="inline">`. When banking's wallet BFF lists `pay` for this origin
(`WALLET_ACTION_ORIGINS` / `WALLET_ACTION_KINDS`, banking docs/WALLET-INTENTS.md) the element
shows the terms and asks the passkey in this page, then dispatches `ev:wallet-result`; else (or
before the list arrives, or without a passkey) it offers the popup on evinvest.ltd as before.
Either result is a hint: the row is read again from banking, and the confirmation's `invoices`
frame turns it paid. `wallet.js` is pinned (`WALLET_SCRIPT_INTEGRITY`, SRI on the script the
loader injects): banking's registry carries no integrity, so a banking release that changes
`wallet.js` needs its new `mfe:pins` hash here, or Pay reads "unavailable"; `.github/workflows/wallet-pin.yml`
(the same file as the conductor's, whose page these elements run in) repins it hourly. The front end loads no Sentry Replay or PostHog; adding either must keep
`/api/auth/stepup/*` and `/cabinet/api/wallet/intents*` out of their network-payload capture
(the step-up proof and the CSRF token ride there).

Paid means posted: `processing` (the payer paid, the ledger has not posted it) is never paid,
and a paid invoice is never anything else. Nothing here writes the journal or `payments`: a
lead's payments are typed in by hand and stay apart. Banking proves the panel twice, by its
client certificate (mTLS) and by a `typ=service` token minted over the same channel
(`ScopeAuthService.MintServiceToken`) and cached until shortly before it lapses. Without
`SCOPE_LEDGER_*` the routes answer 503 `invoices_unavailable`; a grant banking has not given
(`not_granted`) and an unreachable banking (`ledger_unavailable`) are 503 too.

## Booking

FORM-VARIANTS-SPEC, "Booking providers contract" (2026-10-04). Providers, a closed set:
`manual | link | google_calendar | cal_com | native` (`calendly` next, same seams); `native` is ours
([Calendars](#calendars)). The rules are
normative in `contracts/vectors/booking/README.md`: `panel_core::booking::check_config` (the
package's `checkBookingConfig`, compiled) is held to `valid/`, `invalid/` and `urls.json`, the registry
(`crates/panel/tests/it/booking.rs`) and `bookingRequested` to `requested/`. Which provider a
visitor is offered and the link a page opens are the site's (sites-tools).

**A place's `booking`** (place settings, `PlaceLive.booking` in `/api/internal/…/locations`):
`{"default": <provider>, "providers": {<provider>: {"url"}}}`. `manual` and `native` have no page and
are never keys of `providers`; `default` is `manual`, `native` or a key of it. `native` is refused
(422 `native_without_calendar`) for a place in no calendar, and such a place cannot leave its
calendar, nor the calendar be deleted. URL rule (every page): ≤ 2048
printable ASCII, literal `https://`, no `#` nor `\`, no `@`/`:`/`[` in the authority, a dotted
DNS name whose last label is not a number; query allowed. `google_calendar`:
`calendar.app.google/…` or `calendar.google.com/calendar/appointments/…`; `cal_com`:
`cal.evinvest.ltd` or `cal.com`, path exactly `/<user>/<event>`; `link`: any host. A 422 names
`booking.default`, `booking.providers.<p>.url`, ….

**Journal types**

```text
booking.requested@1      site    {lead_ref = subject.lead_id (lead-<row>-<8hex>), provider,
                                 preferred_date?, preferred_part? (manual only), start_at? (native
                                 only, and always)}; no null, no free text; the date 2 days back –
                                 366 ahead of arrival (checked at ingest, not by the registry: a
                                 rebuild never re-judges it). Before its lead's lead.created: verdict
                                 `deferred`, the batch answered 409 + Retry-After 30 (a site's outbox
                                 retries 409/425 on it). Native: given its worker as it is journaled
                                 (Calendars), or rejected `<word>: …`
booking.assigned@1       booking {worker_id, start_at, end_at, hold_until?}: the panel's pick for a
                         panel   native request (source.id native), or an operator's → booked, or
                                 held while hold_until is set; kind booking alone gives a canceled
                                 slot back (a deposit paid after its hold lapsed)
booking.paid@1           booking {external_ref, amount_cents, currency}: a held slot's deposit
                                 (source.id stripe, external_ref its payment_intent) → booked
booking.refunded@1       booking {external_ref, amount_cents, currency}: a deposit given back,
                                 paid for a slot no longer held for it
booking.created@1        booking {provider (with an adapter), external_ref, start_at, end_at?,
                                 match? (ref|contact, exactly with subject.lead_id), version,
                                 booked_at?}; the attendee in pii, sealed
booking.canceled@1       booking {provider, external_ref, version}
booking.set@1            panel   {start_at, end_at?}             → booked
booking.status_changed@1 panel   {status: done|no_show|canceled} → only from booked (canceled:
                         booking  held too); kind booking only cancels, a lapsed hold; the done
                                  that closes it completes the lead
booking.cleared@1        panel   {}                              → none
booking.attached@1       panel   {provider, external_ref}, subject.lead_id the lead
booking.progressed@1     panel   {step: on_the_way|on_site, eta_at (on_the_way only, and always)}
booking.called@1         panel   {}: its worker phoned the customer
booking.photo_added@1    panel   {photo_id, role: before|work|door}; the photo apart (Jobs)
booking.no_show_decided@1 panel  {decision: close|refund}; a rebook is an assign
booking.hold_extended@1  panel   {hold_until}
```

`source.kind = booking` is one kind for every adapter (the provider in the properties); no key
is ever issued for it (nor for `panel`). Migration `20261005090000_booking_source_kind` widened
the journal's CHECK by making `events` again: `-- no-transaction`, `PRAGMA foreign_keys = OFF`
outside a `BEGIN IMMEDIATE` copy, every row, index, trigger and `reporting_ingest_daily` made
again; its test checks the copy byte for byte, `foreign_key_check`, the triggers, and the way
down (refused while a `booking` event exists).

**Projections.** `booking_events` (a row per booking event), `bookings` (a provider's booking:
`(brand, provider, external_ref)`, its id derived from them; its slot, booked or canceled, its
lead and `match` — NULL while unmatched), and a lead's `booking_*` columns, folded
(`panel_core::booking::fold`) from its own booking facts and the events of the providers'
bookings joined to it now. Statuses `none | requested | held | booked | canceled | done | no_show`;
an operator's action not allowed from where it stands is a 409, and the fold passes over it
too, so a race lands where the first left it. A provider's change does not reopen a booking
an operator closed. A provider's booking is joined by: the latest `booking.attached`, else the
match its first event that named a lead was journaled with.

**The seam** (`panel::booking`). Push: `PushSource::verify(PushRequest{brand, headers, body,
now}) → Vec<BookingEvent>`, routed at `POST /api/hooks/booking/{provider}/{brand}` (no
assertion; 256 KiB, 8 at once, 10 s; 401 refused, 400 unreadable, 200 `{written, duplicate,
unchanged, ignored, refused}`); **no push provider is registered** — every provider answers 404
there. Pull: `PullSource::pull(brand, cursor, now) → {events, cursor}`, run by
`Panel::sync_bookings` under a lease per (provider, brand) in `booking_sync` (5 min; retried
after 1 min on failure); the cursor moves only once what it covers is journaled; a cursor the
provider dropped (`CursorExpired`) is a full pull. `Panel::ingest_bookings` journals each
`BookingEvent` with an id derived from (provider, brand, ref, type, revision): a revision seen
again is a duplicate; a slot as it stands already is `unchanged`; a cancellation of a booking
the panel never had is ignored.

**Matching**, once per booking (later events keep its lead): a `lead_ref` naming a lead of the
brand → `ref`; else the attendee's phone (E.164, `phone.json`'s rule) or email (lowercase) against
the `phone` / `email` of the creation PII of the brand's leads created from 14 days before the
booking to 10 minutes after; one lead → `contact`, none or several → unmatched. The leads' PII
is opened under `PANEL_DATA_KEY` only to compare.

**google_calendar, pulled** (`panel_server::google_calendar`). Every minute, each brand whose
owner consented and whose sync is due (`GOOGLE_CALENDAR_SYNC_MINUTES`, 5): the refresh token → an
access token (`oauth2.googleapis.com/token`, cached until a minute before it expires) →
`GET www.googleapis.com/calendar/v3/calendars/{id}/events?singleEvents=true&showDeleted=true`,
first `timeMin` = now − 7 days, then `syncToken`; pages followed (≤ 40 of 250); 410 → full
pull. An event is a booking (`looks_like_booking`, conservative, **unconfirmed against a real
appointment-schedule event**): timed, single (no recurrence), `eventType` default, a guest
with an email who is not `self`, the organizer or a room, not declining, and a marker in the
description — "Booked by" / "Réservé par", a schedule link, or a phone label ("Téléphone",
"Phone number", …; the schedule's form must ask for it). The phone is the line after (or
beside) its label. Version: the event's `etag`; moved: the same id with a new start; a
`cancelled` item is passed on by id (a sync gives its id alone).

A brand whose pull has failed for 15 minutes (in memory, from the first failure of a run of them;
a person's sync does not count) is told as `calendar_lost`, with the error, and again at most
once a day while it goes on; event = the brand and the UTC day.

**Consent, from the editor.** `GOOGLE_OAUTH_CLIENT_ID` / `GOOGLE_OAUTH_CLIENT_SECRET` (one
client, Web kind) and `GOOGLE_OAUTH_REDIRECT_URI` (the conductor's path to the callback, as the
client registers it), all three or none. `POST /api/v1/bookings/google_calendar/{brand}/consent`
(`sa:sites:work:places:edit`, `{calendar_id?, return_to}`) answers Google's consent URL
(offline, prompt=consent, PKCE, a state kept in memory 10 minutes; `return_to` on the redirect's
origin); Google sends the owner to `GET …/callback?state&code`, which trades the code for the
refresh token, keeps it sealed (`google_calendars`: the calendar, `primary` unless named, the
token under `PANEL_DATA_KEY` with the brand as associated data, the key's fingerprint, who and
when), and answers a page that goes on to `return_to`. A new consent replaces the brand's; scope
`calendar.events.readonly`.

**API** (`/api/v1`, Work, writes `sa:sites:work:leads:edit`): a lead's slot set or cleared by
hand and its end, the providers' unmatched bookings and a hand attach; `GET /leads?booking=`
filters by where the booking stands; `Lead.booking` is the lead's booking folded.

## Calendars

The unit of the operation (a category in a city cluster) books on one calendar: a brand's set of
places (a place in one at most), an IANA time zone, and how its slots are cut — every field said,
no default (`panel_core::calendar::Settings`):

```text
duration_minutes 5–720   step_minutes 5–720   buffer_minutes 0–240   notice_minutes 0–43200
horizon_days 1–366 (today and the days after, local)   prepay {amount_cents, currency} | null
routing {explore_bp 0–10000, window_days 1–366, maturity_days ≤ window_days, prior_assignments, currency}
```

Workers are people (name, email lowercase, phone E.164), one across calendars, never deleted (the
journal names them); the first user assertion carrying the email with `email_verified` binds its
`sub` (on a `sa:sites:jobs:own` request). In a calendar each has a week (the places' `hours` shape
and rule, in the calendar's zone), time off as instants `[{from, to}]`, `active`, the areas they
cover (`coverage`: `"all"`, or ≤ 500 five-digit postal codes) and the operator's `priority_bp`
(0–100 000, 10 000 = 1×); at most 64 workers a calendar. Tables
`calendars` (deleted softly), `calendar_places`, `workers`, `calendar_workers`; every change of a
calendar or of a worker's standing in it goes to append-only `calendar_changes` in its write
transaction, under `expected_updated_at` (409 `stale`), as places' settings do.

- **The grid.** A start is on it when its wall-clock minute from the local midnight is a multiple
  of the step; a time the clocks skip is none, one they repeat its earlier instant
  (`contracts/vectors/booking/start-at.json`, `startAtOf`).
- **Free.** A worker is free at a start when one row of their hours holds `[start, end + buffer]` on
  its local day, no time off overlaps it, and none of their appointments in any calendar (booked,
  done, no-show, or held and not lapsed), each with the buffer after it, does. Place hours do not
  limit slots.
- **The pick**, in the transaction that journals a native `booking.requested` (BEGIN IMMEDIATE, so
  two visitors never take one slot): its lead booked already → `already_booked`; its place in no
  calendar → `native_without_calendar`; off the grid → `slot_off_grid`; sooner than the notice or
  past the horizon → `slot_out_of_range`; no active worker covering the lead's postal code (a lead
  without one: those covering `all`) → `area_not_covered`; none of them free then → `slot_taken`;
  else [Routing](#routing) picks, given it by `booking.assigned` (kind booking, id derived from the
  request's, `occurred_at` after it, `routing` its why). A rejection journals neither event: the page offers another start. With
  `prepay` the slot is `held` 15 minutes (`hold_until`, never past the start) until
  `booking.paid`; the slots read treats a lapsed hold as free at once, and a pass every minute
  cancels it (`booking.status_changed{canceled}`, kind booking) if it is still held then.
- **The deposit** (`panel::deposit`, Stripe Checkout in `panel_server::stripe`). The landing
  reads `GET /api/internal/brands/{brand}/leads/{lead}/pay` → `{url}` while the slot is held,
  else 404 `{"error":"not_held"}`; `url` = `<PANEL_PUBLIC_PAY_BASE>/api/hooks/booking/native/pay/<token>`,
  the token naming the lead under a MAC keyed from `PANEL_DATA_KEY`. That 303s to a Checkout
  Session for the calendar's prepay (card, metadata brand + lead, one per hold by its
  idempotency key, expiring 31 minutes past the hold: Stripe's floor is 30), and back to
  `…/native/paid/<token>`: the slot and the place's phone, no script. Stripe's
  `POST /api/hooks/booking/stripe` (`Stripe-Signature`, 5 minutes) journals
  `checkout.session.completed` as `booking.paid` with what became of the slot, in one write
  transaction, every id derived from Stripe's event (a redelivery is a duplicate):

  ```text
  held, the hold running                                    → paid → booked
  the hold lapsed (released or not yet), a native slot,     → (booking.assigned again, kind booking)
    its worker free then by the rule above, the start ahead     paid → booked
  anything else: taken, an operator's cancel, booked        → (the lapse) paid, refunded → Stripe refunds
  ```

  `booking.refunded` is journaled before Stripe is asked; a failed refund is a 5xx, and Stripe's
  redelivery asks again under the same key. The `booked` rule tells each refund.
- **An operator** gives or moves a slot (`POST …/booking/assign {worker_id, start_at?}`) to an active
  worker of the place's calendar, past their hours or a buffer if they say so, never over another
  of the worker's appointments (409 `worker_busy`); a held slot stays held. `GET
  …/appointments/{brand}/{lead}/free?start_at` lists who could take it, and whether it fits their
  week. Their `booking.assigned` (and a worker's done / no-show) is dated after every event of the
  lead, so the fold reads it last.

```text
GET /api/internal/brands/{brand}/locations/{slug}/slots?from=YYYY-MM-DD&days=1..31[&postal_code=63000]
     no assertion, with the places' reads (32 at once, 3 s)
     200 {time_zone, duration_minutes, prepay, days: [{date, starts: ["HH:MM", …]}], covered?}: the
     starts some active worker covering the postal code (none asked: covering all) is free at, no
     sooner than the notice, none past the horizon; covered only when a postal code was asked; {} for a place
     in no calendar, unknown, or a brand or slug that cannot be one; 404 only when withdrawn;
     400 for another query
```

Under `/api/v1`: calendars and workers (writes `sa:sites:work:places:edit`, reads `…:work:read`,
`gmb=` narrowing calendars to those holding a linked place, workers to those in one, and a calendar's
routing reads to 404 when it holds none), each calendar's leads by the postal code they said
(`GET /coverage?from&to`, UTC days as the funnel counts them, with how many were completed: who
covers a code is the calendar's own read), a calendar's appointments
`?from&to` (RFC 3339, ≤ 62 days: every lead of its places with a slot starting then, any provider,
with its worker, who gave it — `assigned.by` null for the panel's pick — and what the lead chose;
name, phone, address, need with `…:pii:see`; `gmb=` as every read; `pay_url`, the landing's pay
link, while held), its free starts `GET …/slots?from&days` (the landings' read, `Grid::free`, each
start with the workers free at it), and a worker's own (`sa:sites:jobs:own`): `GET /jobs?from&to`,
who they are and their slots only, each with its calendar's `time_zone` and the customer's name,
phone, address, need and locality, and `POST /jobs/{brand}/{lead}/status {done|no_show}` (404 for
one not theirs). The `booked` note names the worker.

### Routing

```text
native request ─▶ members ─ active? covers the lead's postal code? free at the start? ─▶ eligible | excluded{why}
records: the calendar's leads with a worker, slot started in [now − window_days, now − maturity_days),
         not canceled; value = their payments' commission in routing.currency
ev_w    = (v_w·N + k·V) / ((n_w + k)·N)       n_w, v_w theirs; N, V the calendar's; k prior_assignments
score_w = ev_w · priority_bp / 10 000         exploit order: score ↓, that day's load ↑, id ↑
draw    = HMAC(PANEL_DATA_KEY-derived, request id) mod 2^53
          draw mod 10 000 < explore_bp ─▶ explore: eligible by id, the (draw / 10 000) mod n-th
          else                         ─▶ exploit: the first
p_w     = (10 000 − explore_bp)·[first] + explore_bp / n   (journaled per candidate, in millionths)
```

Coverage is by postal code because a landing knows no point, only what the visitor types
(`postalCodeOf`; five digits — France's and the US' shape, the one this assumes). Every
`booking.assigned` the panel makes carries `routing` (`RoutingPick`: the area, the mode, the draw,
explore_bp, the calendar's record, every candidate with its record, ev, priority, score, load and
p, every member left out and why), projected to `routing_picks`. A payment in another currency
than the calendar routes by is refused when an operator records it (422) and fails a read that
would count it (500): a record never silently leaves one out. The routing currency changes only
while the window holds no pick (409 `routing_currency_in_use`). The migration that brought routing
took each calendar's currency from its brand's pricing, else its prepay, and refused a calendar
with neither.

Reads (`…:work:read`): `GET …/routing` — the settings and their revision, the calendar's mean
commission (the prior), each worker's record, ev (split: their own mean and its weight
n / (n + k)), score and rank among the active, counted outcomes (done, no-show, open, paid, done
unpaid, billed) with their rates beside the calendar's (no-show and paid shares, billed per paid
job, done unpaid per worker who worked), received against implied (Σp) with Σp(1−p) for the band,
overall and by local week, the changes that moved it (`calendar_changes`: settings, a worker
joined, active, coverage, priority, each with its value before and after), and the random share by
month (random picks per worker, ev given up against always the first);
`GET …/routing/preview?start_at&postal_code&worker_id&priority_bp` — who a request would go to now
and each one's chance; with a what-if priority, that ranking under it and the window's implied
shares as recorded and as they would have been (re-ranked from each pick's journaled candidates);
`GET …/routing/workers/{worker}` — the window's slots given them, each with how (the panel's pick
and how many could take it; an operator's move to them, a re-timing not counted; or journaled before
routing), their lead's postal code, its outcome (paid or not, billed, commission) and when it matures; their
ev, score and own mean at each pick they were a candidate of; when they joined; and their rank in
each of their calendars (`gmb=` narrowing them). An appointment's `pick` is its journaled why with
whom it chose (the `booking.assigned`'s worker) and the settings' revision and window it ran under
(`calendar_changes` as of the pick). Who changed or moved something is named as the panel last
saw them asserted (`users`, kept as a `Caller` comes: a name, else the email of one who only acted
in another's account). Demand by area is
the leads' postal codes, journaled whatever their booking did.

## Jobs

A booked slot's course as its worker tells it from their phone (`sa:sites:jobs:own`, theirs
only: another's is 404), and the operator's calls on it (`panel::job`). Every step is an event of
kind `panel`, dated after the lead's last, folded into `BookingState` like the rest:

```text
booked ─ on the way {eta_minutes} ─▶ progress on_the_way, eta_at        late: past max(start, eta) by
       ─ on site ──────────────────▶ progress on_site                    JOB_LATE_AFTER (10 min), not on site
       ─ photo {before|work|door} ─▶ booking.photo_added
       ─ done (a work photo) ──────▶ done ─ paid {amount, cash|card} ─▶ payment.received{method},
       │                                     commission = amount × the member's commission_bp
       └ no show (on site, a door photo) ─▶ no_show ─ operator: close (deposit kept)
                                                    ─ operator: refund ─▶ Stripe, then decided + refunded
                                                    ─ operator: assign ─▶ booked again (a rebook)
held ─ operator: hold {until} (past the hold, before the start, ≤ 23 h ahead) ─▶ hold_until moved
```

- **Progress** belongs to the slot: a move to another worker or start (an assign, a set) clears
  it, and only booked slots move forward (on the way, then on site; never back).
- **Evidence.** A done job needs a `work` photo, a no-show a `door` one and its worker on site
  (409 `photo_required`, `not_arrived`). A note goes in the closing event's PII.
- **Photos** (`PhotoStore`): a JPEG ≤ 1 MiB, ≤ 12 a job, its APP1–APP15 and COM segments
  (EXIF and its GPS, XMP, comments) dropped, sealed under `PANEL_DATA_KEY` with its id as
  associated data, then put in the store by its id; `job_photos` keeps the key, size,
  fingerprint, worker and time. Its row comes first (`journaled` 0), the object, then the
  event, whose projection marks the row: an upload whose event never came is deleted after an
  hour, a photo at 120 days (its row kept, `purged_at`; reads answer 410 `gone`). The worker
  reads their job's, an operator holding `pii:see` any lead's.
- **The worker's payment** is a hand entry like any, its `method` said; our commission is their
  share in the calendar (`commission_bp`, set by `PUT …/workers/{worker}/commission`), and while
  none is agreed their payment is refused (409 `commission_unsaid`): no default.
- **Texts to the customer** (the ETA, the review ask) go from the worker's own phone (`sms:`), in
  the customer's language and naming the brand as they know it: the job's `locale` (`lead.created`'s,
  the page the lead was sent from) and `brand_name` (the brand's latest `brand.declared`, which
  its landing sends at every start, read from the journal). The wording per language is the
  front end's (`views/jobs/model/customer-text.ts`, fr and en). No locale, or one without
  texts: the worker picks the language; no name declared: no text, and the worker is told why.
- **A no-show's deposit** is the operator's call, once (`Idempotency-Key` required; 409
  `already_decided`): close keeps it; refund asks Stripe under a key derived from the
  decision's, then journals the decision and `booking.refunded` (kind booking) in one
  transaction, so a decision journaled is a refund made, and a retry after a failed write asks
  Stripe again for the same refund.

## Invariants

- **The site ↔ panel contract has one source.** `panel_core` and `contracts/proto/sa/v1` are the
  only source of what the sites read from the panel and send to it; `@evinvest/sites-contract`
  is its only TS form (generated, its checks compiled from panel_core, priceOf held to contracts/vectors). Nothing re-types
  it — not the front end, not sites-tools, not a brand. A wire change is accepted by a panel in
  production before any site sends it.
- **Sites trusts only the conductor's assertion.** Every route that reads or writes the
  business takes one (The conductor's assertion); the open ones are the landings' reads, the
  providers' webhooks (their own signatures), a deposit's pay and paid pages (a token MAC'd under
  `PANEL_DATA_KEY`, naming one lead), the bundle and `/health`. sites_panel calls no one for who
  a caller is.
- **The journal is append-only.** `events` rows are inserted once. Triggers refuse `DELETE`,
  `TRUNCATE`, and any `UPDATE` but of `status`/`status_reason`, which the rebuild rewrites when
  the registry has changed its mind about an event. Everything else is derived from it.
- **An event is its id.** The source issues a UUIDv7; the journal is keyed by it. A resend is
  `duplicate`; the same id with other content (compared as a MAC of the event in canonical
  form, so field spelling and key order do not matter, under a key derived from
  `PANEL_DATA_KEY`, so a dump cannot confirm a guess at the PII it covers) is `rejected`.
  Delivery is at-least-once on the sources' side, exactly-once in the journal.
- **Unknown types are kept, not dropped** (§3.2): stored as `unregistered`, not projected, and
  judged again by `sites_panel rebuild-projections` — which is how a type registered later
  picks up what arrived before it. Known types are checked strictly: unknown fields, a wrong
  vocabulary word, a lead event without a lead are rejected, and not journaled.
- **A key writes what it was registered for.** The conductor authenticates: it holds each key's
  kind and brands and checks its MAC over the body; its assertion names them and binds the
  body. Sites permits: `source.id` must be the key id, and an event claiming another source,
  another brand, or another kind (a site key cannot pass its events off as typed in by hand)
  is rejected; a kind no key is issued for (`panel`, `booking`) is refused whole. Events of
  kind `panel` are the manual ones (§10a), and every projection row carries `manual`.
- **A kind writes only its types** (`panel_core::event::may_write`): `lead.created` from `site`,
  `panel` or `bot`; `lead.contacted` and the calls from `panel` or `telephony`; quotes, wins,
  losses, completed jobs and payments from `panel` alone (payments are entered by hand), and so a
  job's course (`booking.progressed`, `.called`, `.photo_added`, `.no_show_decided`,
  `.hold_extended`: a worker's word is typed by hand through the panel too); a brand's
  declarations (`experiments.declared`, `brand.declared`) from `site` alone.
  Unknown types are open to every kind. Checked on the grant at ingest and again by the
  registry, so the rebuild drops anything that slipped in.
- **A lead is created once.** Of several `lead.created`, the first journaled counts (by
  `received_at`, then id) and the others are left out of the projection, so a source cannot
  back-date a creation to take over someone else's lead.
- **Projections are functions of the journal.** A lead is never patched: every event about it
  recomputes its row from all its registered events (`panel_core::lead::fold`, ordered by
  `(occurred_at, id)`, so arrival order does not matter), inside the transaction that
  journaled the event. The rebuild runs the same code in one transaction, so it lands on the
  same state; the tests check that it does. Ingest and the rebuild do not interleave, nor two
  events of one lead: every transaction that writes begins `BEGIN IMMEDIATE`, taking SQLite's
  one write lock up front, so writers queue (up to `busy_timeout`, 10 s) and readers, in WAL,
  go on reading the last commit. Calls and payments are one row per event.
- **A pick is journaled with its inputs and never recomputed.** Who a native request went to, and
  why, is decided once, under the write lock, and journaled on its `booking.assigned`; the rebuild
  and every read take the journaled why, never a ranking made again from today's records,
  priorities or key.
- **Stages move forward** through created → contacted → quoted → won → completed → paid; a
  `lead.lost` moves a lead to `lost` from anywhere, and later progress reopens it. Stage times
  are when each stage was first reached.
- **PII never sits in the clear.** `pii` is sealed per event (XChaCha20-Poly1305, the event id
  as associated data) under `PANEL_DATA_KEY`, whose fingerprint is stored beside every blob.
  The free text a customer typed goes in `pii`, not `properties`, and so does a worker's note on
  a job. The notes rendered from it are sealed the same way, and a job's photo (its id as
  associated data) before it leaves the process for its store.
- **Reporting has no PII.** The `reporting_*` views over the projections and a daily ingest
  count select no `properties` or `pii_sealed`: what anything reading a copy of the database (a
  dashboard on the replica, an export) should be pointed at instead of the tables. SQLite has
  no roles to enforce that; whoever holds the file holds everything, sealed PII included —
  which is why PII is sealed.
- **The schema guards the journal.** `events` refuses DELETE and any UPDATE but of
  `status`/`status_reason` (compared NULL-safe, so writing a value back unchanged passes).
  Tables are STRICT, foreign keys enforced (`PRAGMA foreign_keys = ON` on every connection).
- **One file, migrated on open.** `PANEL_DB_PATH` names it (`/data/sites_panel.db` in the
  image); every command, `serve` included, creates it if missing and applies the migrations it
  lacks before anything else (`sites_panel migrate` does only that). A migration newer than
  the build is let be: that is a rollback onto a schema moved on. Timestamps are INTEGER
  microseconds since the epoch, days `YYYY-MM-DD` text, UUIDs 16-byte blobs, JSON text that
  must parse. The jobs' photos are not in it: they are objects in `PANEL_PHOTOS`' store, the
  file keeping where each is.
- **Secrets come from the environment, or through the API and sealed at once.** The process's
  own (`PANEL_DATA_KEY`, `SENTRY_DSN`, `GOOGLE_OAUTH_CLIENT_SECRET`, `STRIPE_SECRET_KEY`,
  `STRIPE_WEBHOOK_SECRET`, `PANEL_PHOTOS_S3_SECRET_ACCESS_KEY`) through `ev_lib::settings`;
  a brand's Google Calendar refresh token through its owner's consent, sealed
  (XChaCha20-Poly1305 under `PANEL_DATA_KEY`, the brand as associated data, the key's
  fingerprint beside it) before it is stored, and opened only by the pull. With `APP_ENV=production`, `PANEL_DB_PATH`, `PANEL_DATA_KEY`,
  `PANEL_ASSERTION_KEYS` and the photos' `PANEL_PHOTOS` with five `PANEL_PHOTOS_S3_*` are
  required at boot (`sites_panel --print-required-vars` lists them).

## Deploy requirements

- **One image, no public route.** The image carries the binary and the front end's bundle
  (`PANEL_MFE_DIR`; `mfe-sites.js` / `mfe-sites.css` `no-cache`, the hashed chunks `immutable`).
  The conductor reaches it by service DNS for `/api/sites/*` (→ `/api/v1/*`), ingest,
  `/api/hooks` and `/mfe/sites/*` (→ `/mfe/*`), and reads `/api/conductor/*`.
- **The contract** (`nix eval .#containers.<system>.sites_panel.contract`) names the port
  (59121), `/health`, `APP_ENV=production`, the variables required, secret and optional,
  `PANEL_DB_PATH`, the volume (`mounts = [ "/data" ]`) and the SQLite file on it to replicate
  (`sqlite = [ "/data/sites_panel.db" ]`), and the egress. `checks.contract-env` fails the
  flake when its list of required variables and the binary's `--print-required-vars` disagree.
- **Who may connect:** the NetworkPolicy admits the conductor, and the landings' pods for
  `/api/internal` (their places' settings, pricing and experiments' overrides; no assertion).
- **PostHog, outbound only.** With `POSTHOG_PROJECT_API_KEY` the pods need egress to
  `us.i.posthog.com:443` (or wherever `POSTHOG_HOST` points). The key is the project's public
  `phc_` key, not a secret. The experiments' links (`POSTHOG_PROJECT_ID`, `POSTHOG_APP_HOST`)
  are opened by the browser: no egress for them.
- **Google, outbound only.** With the booking pull configured the pods need egress to
  `oauth2.googleapis.com:443` and `www.googleapis.com:443`. `/api/hooks/booking` is public
  through the conductor (no push provider is registered yet: 404s), rate-limited per IP at
  the edge.
- **Stripe, both ways.** With `STRIPE_SECRET_KEY`, `STRIPE_WEBHOOK_SECRET` and
  `PANEL_PUBLIC_PAY_BASE` (all or none) the pods need egress to `api.stripe.com:443`; Stripe's
  webhook and the visitors' pay links come in on `/api/hooks/booking`, public through the
  conductor. Without them a calendar asking a deposit is refused (503 `payments_unavailable`),
  and `serve` does not start while one does. The Stripe account's webhook endpoint:
  `<PANEL_PUBLIC_PAY_BASE>/api/hooks/booking/stripe`, event `checkout.session.completed`.
- **The jobs' photos in a bucket.** `PANEL_PHOTOS=s3` (the image's, with
  `PANEL_PHOTOS_S3_REGION=auto`): `PANEL_PHOTOS_S3_ENDPOINT` (`https://<account>.r2.cloudflarestorage.com`),
  `PANEL_PHOTOS_S3_BUCKET`, and an R2 token reading, writing and deleting its objects
  (`PANEL_PHOTOS_S3_ACCESS_KEY_ID`, `PANEL_PHOTOS_S3_SECRET_ACCESS_KEY`, the Secret's). Egress on
  443, which `hosts` opens already. No bucket lifecycle rule is needed: the purge pass deletes each
  object at 120 days. Locally `PANEL_PHOTOS=local` with `PANEL_PHOTOS_DIR`; `serve` does not
  start with neither named.
- **banking's ScopeLedger within reach.** With `SCOPE_LEDGER_ADDR` (`https://…:50054`) and the
  three `SCOPE_LEDGER_TLS_*_PEM_FILE` files mounted at `/etc/settings`, the pods need egress
  to that address. Banking must map the client certificate to its client and grant it
  `(client sa, scope sa, prefix sa:)`; until then every invoice is 503 `not_granted`.
- **One pod, a volume, litestream.** The database is the file on `/data`, a volume writable
  by uid 65534 that the cluster replicates off the pod with litestream (to R2) and restores
  on an empty volume. One writer: one replica, rolled out with `Recreate`, never two pods on
  the volume at once. No init container: `serve` migrates on start, so rolling out an image
  with a new migration applies it, and rolling the image back does not undo it.
