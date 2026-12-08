-- Back to before the calendars: their tables dropped, `leads` and `booking_events` with the CHECKs of
-- before and without the worker and the hold. Refused while the journal holds a native booking, an
-- assignment or a deposit: the build this goes back to cannot read them, and its rebuild would
-- drop them from the projections.

CREATE TEMP TABLE no_native (
	n INTEGER NOT NULL CHECK (n = 0)
);
INSERT INTO no_native SELECT count(*) FROM events WHERE type IN ('booking.assigned', 'booking.paid')
	OR (type = 'booking.requested' AND json_extract(properties, '$.provider') = 'native');
DROP TABLE no_native;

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
	booking_status TEXT CHECK (booking_status IN ('requested', 'booked', 'canceled', 'done', 'no_show')),
	booking_provider TEXT CHECK (booking_provider IN ('manual', 'link', 'google_calendar', 'cal_com')),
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
	kind TEXT NOT NULL CHECK (kind IN ('requested', 'created', 'canceled', 'set', 'status_changed', 'cleared', 'attached')),
	provider TEXT CHECK (provider IN ('manual', 'link', 'google_calendar', 'cal_com')),
	-- A provider's booking: set exactly for its own events and an attachment.
	external_ref TEXT,
	-- The lead the event names (a provider's: the one it was matched to as it arrived).
	lead_id TEXT,
	-- `status_changed`: done | no_show | canceled.
	status TEXT CHECK (status IN ('done', 'no_show', 'canceled')),
	-- `created`, `set` and `assigned`: the slot's start.
	start_at INTEGER,
	occurred_at INTEGER NOT NULL,
	CHECK ((external_ref IS NOT NULL) = (kind IN ('created', 'canceled', 'attached'))),
	CHECK ((status IS NOT NULL) = (kind = 'status_changed'))
) STRICT;

INSERT INTO booking_events_new (event_id, brand_id, kind, provider, external_ref, lead_id, status, start_at, occurred_at)
SELECT event_id, brand_id, kind, provider, external_ref, lead_id, status, start_at, occurred_at FROM booking_events;

DROP TABLE booking_events;
ALTER TABLE booking_events_new RENAME TO booking_events;

CREATE INDEX booking_events_by_booking ON booking_events (brand_id, provider, external_ref) WHERE external_ref IS NOT NULL;

DROP TABLE calendar_changes;
DROP TABLE calendar_workers;
DROP TABLE workers;
DROP TABLE calendar_places;
DROP TABLE calendars;
