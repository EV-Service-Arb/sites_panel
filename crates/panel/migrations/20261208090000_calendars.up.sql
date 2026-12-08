-- Native calendars (conductor/tmp/ongoing_dev/calendar.md): a brand's calendars, each a set of its
-- places with a time zone and how its slots are cut; the workers, and each one's week, time off and
-- standing in a calendar; every change to a calendar, append-only. A lead's booking gains the
-- worker it is given to and, while held for a deposit, when the hold lapses; the provider `native`
-- and the status `held` widen the CHECKs.
--
-- SQLite cannot alter a CHECK, so `leads` and `booking_events` are made again, as
-- 20261007090100_lead_messenger did: a new table, the rows copied, the old one dropped and the
-- new one renamed into its place, its indexes made again; the two views over `leads` dropped
-- first and made again as they were. Nothing references either table, and both are projections:
-- the new columns, NULL in every row copied, are what the journal has no event for yet.

CREATE TABLE calendars (
	id INTEGER PRIMARY KEY,
	brand_id TEXT NOT NULL,
	name TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 80),
	-- IANA, as jiff resolves it.
	time_zone TEXT NOT NULL CHECK (length(time_zone) BETWEEN 1 AND 64),
	-- panel_core::calendar::Settings, every field.
	settings TEXT NOT NULL CHECK (json_valid(settings) AND json_type(settings) = 'object'),
	-- Strictly increasing per calendar: the token of optimistic concurrency.
	updated_at INTEGER NOT NULL,
	updated_by TEXT NOT NULL,
	updated_by_user BLOB CHECK (length(updated_by_user) = 16),
	-- Set once: the calendar is gone from every read, its places free; its history stays.
	deleted_at INTEGER
) STRICT;

-- A place is in one calendar at most, of its own brand.
CREATE TABLE calendar_places (
	calendar_id INTEGER NOT NULL REFERENCES calendars (id),
	brand_id TEXT NOT NULL,
	location_id TEXT NOT NULL,
	PRIMARY KEY (brand_id, location_id),
	FOREIGN KEY (brand_id, location_id) REFERENCES places (brand_id, location_id)
) STRICT;

CREATE INDEX calendar_places_by_calendar ON calendar_places (calendar_id);

-- A subcontracted worker: who an operator added, and the user who signed in with that verified
-- email first (`sub`, NULL until then). One person, any number of calendars. Never deleted: the
-- journal names them (booking.assigned).
CREATE TABLE workers (
	id INTEGER PRIMARY KEY,
	name TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 80),
	email TEXT NOT NULL UNIQUE CHECK (email = lower(email) AND length(email) BETWEEN 3 AND 254),
	phone TEXT,
	sub BLOB UNIQUE CHECK (length(sub) = 16),
	created_at INTEGER NOT NULL,
	updated_at INTEGER NOT NULL
) STRICT;

CREATE TRIGGER workers_no_delete BEFORE DELETE ON workers
BEGIN
	SELECT RAISE(ABORT, 'workers are named by the journal: DELETE refused');
END;

-- A worker in a calendar: their week (the places' hours' shape), their time off as instants, and
-- whether the calendar gives them slots.
CREATE TABLE calendar_workers (
	calendar_id INTEGER NOT NULL REFERENCES calendars (id),
	worker_id INTEGER NOT NULL REFERENCES workers (id),
	hours TEXT NOT NULL CHECK (json_valid(hours) AND json_type(hours) = 'array'),
	time_off TEXT NOT NULL CHECK (json_valid(time_off) AND json_type(time_off) = 'array'),
	active INTEGER NOT NULL CHECK (active IN (0, 1)),
	updated_at INTEGER NOT NULL,
	PRIMARY KEY (calendar_id, worker_id)
) STRICT;

CREATE INDEX calendar_workers_by_worker ON calendar_workers (worker_id);

-- Every change to a calendar, append-only: the calendar (`create`, `set`, `delete`; name, time zone,
-- settings, places) or one worker's standing in it (`member`), before and after, who and when.
CREATE TABLE calendar_changes (
	id BLOB PRIMARY KEY CHECK (length(id) = 16),
	calendar_id INTEGER NOT NULL REFERENCES calendars (id),
	at INTEGER NOT NULL,
	kind TEXT NOT NULL CHECK (kind IN ('create', 'set', 'delete', 'member')),
	worker_id INTEGER REFERENCES workers (id),
	changed_by TEXT NOT NULL,
	changed_by_user BLOB CHECK (length(changed_by_user) = 16),
	before TEXT NOT NULL CHECK (json_valid(before) AND json_type(before) = 'object'),
	after TEXT NOT NULL CHECK (json_valid(after) AND json_type(after) = 'object'),
	CHECK ((kind = 'member') = (worker_id IS NOT NULL))
) STRICT;

CREATE INDEX calendar_changes_by_calendar ON calendar_changes (calendar_id, at);

CREATE TRIGGER calendar_changes_no_delete BEFORE DELETE ON calendar_changes
BEGIN
	SELECT RAISE(ABORT, 'calendar_changes is append-only: DELETE refused');
END;

CREATE TRIGGER calendar_changes_no_update BEFORE UPDATE ON calendar_changes
BEGIN
	SELECT RAISE(ABORT, 'calendar_changes is append-only: UPDATE refused');
END;

DROP VIEW reporting_funnel_daily;
DROP VIEW reporting_leads;

CREATE TABLE leads_new (
	brand_id TEXT NOT NULL,
	lead_id TEXT NOT NULL,
	location_id TEXT,
	job_id TEXT,
	stage TEXT NOT NULL CHECK (stage IN ('created', 'contacted', 'quoted', 'won', 'completed', 'paid', 'lost')),
	channel TEXT CHECK (channel IN ('form', 'phone_inbound', 'callback', 'whatsapp', 'telegram')),
	manual INTEGER NOT NULL CHECK (manual IN (0, 1)),
	-- When the lead first reached each stage.
	created_at INTEGER,
	contacted_at INTEGER,
	quoted_at INTEGER,
	won_at INTEGER,
	completed_at INTEGER,
	paid_at INTEGER,
	lost_at INTEGER,
	lost_reason TEXT,
	last_event_id BLOB NOT NULL REFERENCES events (id),
	last_event_at INTEGER NOT NULL,
	suspect TEXT CHECK (suspect IN ('rate_limited', 'too_fast')),
	flow TEXT CHECK (flow IN ('quote', 'estimate', 'fixed')),
	-- Integer cents, EUR TTC.
	quoted_cents INTEGER CHECK (quoted_cents >= 0),
	pricing_valid_from TEXT CHECK (date(pricing_valid_from) IS pricing_valid_from),
	-- A JSON object, input id → value id.
	estimate_inputs TEXT CHECK (json_valid(estimate_inputs) AND json_type(estimate_inputs) = 'object'),
	booking_status TEXT CHECK (booking_status IN ('requested', 'held', 'booked', 'canceled', 'done', 'no_show')),
	booking_provider TEXT CHECK (booking_provider IN ('manual', 'link', 'google_calendar', 'cal_com', 'native')),
	booking_start_at INTEGER,
	booking_end_at INTEGER,
	booking_external_ref TEXT,
	booking_match TEXT CHECK (booking_match IN ('ref', 'contact', 'manual')),
	booking_preferred_date TEXT CHECK (date(booking_preferred_date) IS booking_preferred_date),
	booking_preferred_part TEXT CHECK (booking_preferred_part IN ('morning', 'afternoon', 'evening')),
	-- The ref the customer carries into a messenger (`AQ-7K3F`), from its lead.created. Not unique:
	-- a ref names the brand's newest lead carrying it.
	message_ref TEXT CHECK (message_ref GLOB '[A-Z][A-Z]*-[0-9A-Z][0-9A-Z][0-9A-Z][0-9A-Z]*'),
	-- When the customer first wrote on a messenger (lead.messaged), and on which.
	messaged_at INTEGER,
	messaged_channel TEXT CHECK (messaged_channel IN ('whatsapp', 'telegram')),
	-- The worker the slot is given to (booking.assigned).
	booking_worker INTEGER,
	-- While held: when the hold lapses unpaid.
	booking_hold_until INTEGER,
	CHECK ((booking_hold_until IS NOT NULL) = (booking_status IS 'held')),
	CHECK ((messaged_at IS NULL) = (messaged_channel IS NULL)),
	PRIMARY KEY (brand_id, lead_id)
) STRICT;

INSERT INTO leads_new (brand_id, lead_id, location_id, job_id, stage, channel, manual, created_at, contacted_at, quoted_at, won_at, completed_at,
	paid_at, lost_at, lost_reason, last_event_id, last_event_at, suspect, flow, quoted_cents, pricing_valid_from, estimate_inputs,
	booking_status, booking_provider, booking_start_at, booking_end_at, booking_external_ref, booking_match, booking_preferred_date,
	booking_preferred_part, message_ref, messaged_at, messaged_channel)
SELECT brand_id, lead_id, location_id, job_id, stage, channel, manual, created_at, contacted_at, quoted_at, won_at, completed_at,
	paid_at, lost_at, lost_reason, last_event_id, last_event_at, suspect, flow, quoted_cents, pricing_valid_from, estimate_inputs,
	booking_status, booking_provider, booking_start_at, booking_end_at, booking_external_ref, booking_match, booking_preferred_date,
	booking_preferred_part, message_ref, messaged_at, messaged_channel
FROM leads;

DROP TABLE leads;
ALTER TABLE leads_new RENAME TO leads;

CREATE INDEX leads_by_booking ON leads (booking_status) WHERE booking_status IS NOT NULL;
-- `lead.messaged` and the bots' lookup find a lead by its ref.
CREATE INDEX leads_by_message_ref ON leads (brand_id, message_ref) WHERE message_ref IS NOT NULL;
-- A worker's appointments, in any calendar: who is free.
CREATE INDEX leads_by_worker ON leads (booking_worker, booking_start_at) WHERE booking_worker IS NOT NULL;

CREATE VIEW reporting_leads AS
SELECT brand_id, lead_id, location_id, job_id, stage, channel, manual, suspect,
	created_at, contacted_at, quoted_at, won_at, completed_at, paid_at, lost_at, lost_reason, last_event_at,
	flow, quoted_cents, pricing_valid_from, estimate_inputs,
	message_ref, messaged_at, messaged_channel
FROM leads;

-- The personal funnel (stages 5–10) by the day leads came in: how many reached each stage;
-- `estimate` and `fixed` the leads of the priced flows (the rest said quote or nothing); `messaged`
-- those whose customer wrote on a messenger.
CREATE VIEW reporting_funnel_daily AS
SELECT date(created_at / 1000000, 'unixepoch') AS day, brand_id, location_id,
	count(*) AS leads,
	count(contacted_at) AS contacted,
	count(quoted_at) AS quoted,
	count(won_at) AS won,
	count(completed_at) AS completed,
	count(paid_at) AS paid,
	count(*) FILTER (WHERE stage = 'lost') AS lost_now,
	count(*) FILTER (WHERE manual) AS manual,
	count(suspect) AS suspect,
	count(*) FILTER (WHERE flow = 'estimate') AS estimate,
	count(*) FILTER (WHERE flow = 'fixed') AS fixed,
	count(messaged_at) AS messaged
FROM leads
WHERE created_at IS NOT NULL
GROUP BY 1, 2, 3;

CREATE TABLE booking_events_new (
	event_id BLOB PRIMARY KEY REFERENCES events (id),
	brand_id TEXT NOT NULL,
	kind TEXT NOT NULL CHECK (kind IN ('requested', 'created', 'canceled', 'set', 'status_changed', 'cleared', 'attached', 'assigned', 'paid')),
	provider TEXT CHECK (provider IN ('manual', 'link', 'google_calendar', 'cal_com', 'native')),
	-- A provider's booking: set exactly for its own events and an attachment.
	external_ref TEXT,
	-- The lead the event names (a provider's: the one it was matched to as it arrived).
	lead_id TEXT,
	-- `status_changed`: done | no_show | canceled.
	status TEXT CHECK (status IN ('done', 'no_show', 'canceled')),
	-- `created`, `set` and `assigned`: the slot's start.
	start_at INTEGER,
	occurred_at INTEGER NOT NULL,
	-- `assigned`: the worker given the slot.
	worker_id INTEGER,
	CHECK ((worker_id IS NOT NULL) = (kind = 'assigned')),
	CHECK ((external_ref IS NOT NULL) = (kind IN ('created', 'canceled', 'attached'))),
	CHECK ((status IS NOT NULL) = (kind = 'status_changed'))
) STRICT;

INSERT INTO booking_events_new (event_id, brand_id, kind, provider, external_ref, lead_id, status, start_at, occurred_at)
SELECT event_id, brand_id, kind, provider, external_ref, lead_id, status, start_at, occurred_at FROM booking_events;

DROP TABLE booking_events;
ALTER TABLE booking_events_new RENAME TO booking_events;

CREATE INDEX booking_events_by_booking ON booking_events (brand_id, provider, external_ref) WHERE external_ref IS NOT NULL;
