-- Routing across a calendar's workers (docs/ARCHITECTURE.md, Routing): where a lead is (its postal
-- code, from lead.created), which areas each worker covers in a calendar and how much the operator
-- prefers them, how each calendar routes (settings.routing), and every pick's why, projected from
-- the booking.assigned that carries it.
--
-- Nothing is assumed for the rows already there; what the migration says is said once, in each
-- row's history: every member covers `all` at priority 1× (10 000 bp), and every calendar routes
-- with no random share (explore_bp 0), a 90-day window, 14 days to mature, a prior of 5
-- assignments, in the currency its brand's pricing says, else its prepay's. Until a record exists
-- that is the pick as it was: every score 0, the fewest that day, then the lowest id. A calendar
-- whose currency neither says fails the migration, named.

ALTER TABLE leads ADD COLUMN postal_code TEXT CHECK (postal_code GLOB '[0-9][0-9][0-9][0-9][0-9]');

CREATE INDEX leads_by_area ON leads (brand_id, postal_code) WHERE postal_code IS NOT NULL;

DROP VIEW reporting_leads;

CREATE VIEW reporting_leads AS
SELECT brand_id, lead_id, location_id, job_id, stage, channel, manual, suspect,
	created_at, contacted_at, quoted_at, won_at, completed_at, paid_at, lost_at, lost_reason, last_event_at,
	flow, quoted_cents, pricing_valid_from, estimate_inputs,
	message_ref, messaged_at, messaged_channel, postal_code
FROM leads;

CREATE TEMP TABLE routing_currency (
	calendar_id INTEGER PRIMARY KEY,
	brand_id TEXT NOT NULL,
	currency TEXT
);

CREATE TEMP TRIGGER routing_currency_said BEFORE INSERT ON routing_currency WHEN NEW.currency IS NULL
BEGIN
	SELECT RAISE(ABORT, 'calendar ' || NEW.calendar_id || ' of brand ' || NEW.brand_id
		|| ': neither the brand''s pricing nor the calendar''s prepay names a currency to route by; give it one of them, then migrate');
END;

INSERT INTO routing_currency (calendar_id, brand_id, currency)
SELECT c.id, c.brand_id, COALESCE(
	(SELECT json_extract(p.model, '$.currency') FROM pricing p WHERE p.brand_id = c.brand_id AND p.model IS NOT NULL),
	json_extract(c.settings, '$.prepay.currency'))
FROM calendars c;

UPDATE calendars SET
	settings = json_set(settings, '$.routing', json_object(
		'explore_bp', 0, 'window_days', 90, 'maturity_days', 14, 'prior_assignments', 5,
		'currency', (SELECT currency FROM routing_currency r WHERE r.calendar_id = calendars.id))),
	updated_at = max(updated_at + 1, CAST(unixepoch('subsec') * 1000000 AS INTEGER)),
	updated_by = 'migration 20261221090000_routing',
	updated_by_user = NULL;

INSERT INTO calendar_changes (id, calendar_id, at, kind, worker_id, changed_by, changed_by_user, before, after)
SELECT randomblob(16), c.id, c.updated_at, 'set', NULL, 'migration 20261221090000_routing', NULL,
	json_remove(cal.after, '$.settings.routing'), cal.after
FROM calendars c
JOIN (
	SELECT c2.id, json_object('name', c2.name, 'time_zone', c2.time_zone, 'settings', json(c2.settings),
		'places', (SELECT json_group_array(location_id) FROM (SELECT location_id FROM calendar_places WHERE calendar_id = c2.id ORDER BY location_id))) AS after
	FROM calendars c2
) cal ON cal.id = c.id;

DROP TABLE routing_currency;

-- A worker in a calendar gains the areas they serve there (`"all"`, or an array of postal codes)
-- and the operator's priority. No column default: every write names them.
CREATE TABLE calendar_workers_new (
	calendar_id INTEGER NOT NULL REFERENCES calendars (id),
	worker_id INTEGER NOT NULL REFERENCES workers (id),
	hours TEXT NOT NULL CHECK (json_valid(hours) AND json_type(hours) = 'array'),
	time_off TEXT NOT NULL CHECK (json_valid(time_off) AND json_type(time_off) = 'array'),
	active INTEGER NOT NULL CHECK (active IN (0, 1)),
	coverage TEXT NOT NULL CHECK (json_valid(coverage) AND (coverage = '"all"' OR json_type(coverage) = 'array')),
	-- 10 000 is 1×.
	priority_bp INTEGER NOT NULL CHECK (priority_bp BETWEEN 0 AND 100000),
	updated_at INTEGER NOT NULL,
	PRIMARY KEY (calendar_id, worker_id)
) STRICT;

INSERT INTO calendar_workers_new (calendar_id, worker_id, hours, time_off, active, coverage, priority_bp, updated_at)
SELECT calendar_id, worker_id, hours, time_off, active, '"all"', 10000, max(updated_at + 1, CAST(unixepoch('subsec') * 1000000 AS INTEGER))
FROM calendar_workers;

INSERT INTO calendar_changes (id, calendar_id, at, kind, worker_id, changed_by, changed_by_user, before, after)
SELECT randomblob(16), calendar_id, updated_at, 'member', worker_id, 'migration 20261221090000_routing', NULL,
	json_object('hours', json(hours), 'time_off', json(time_off), 'active', json(CASE active WHEN 1 THEN 'true' ELSE 'false' END)),
	json_object('hours', json(hours), 'time_off', json(time_off), 'active', json(CASE active WHEN 1 THEN 'true' ELSE 'false' END),
		'coverage', json(coverage), 'priority_bp', priority_bp)
FROM calendar_workers_new;

DROP TABLE calendar_workers;
ALTER TABLE calendar_workers_new RENAME TO calendar_workers;

CREATE INDEX calendar_workers_by_worker ON calendar_workers (worker_id);

-- The panel's picks, a row per booking.assigned carrying its why: the board draws them, the
-- standing counts them. A projection: cleared and refilled by the rebuild, from the journal.
CREATE TABLE routing_picks (
	event_id BLOB PRIMARY KEY REFERENCES events (id),
	brand_id TEXT NOT NULL,
	lead_id TEXT NOT NULL,
	calendar_id INTEGER NOT NULL,
	worker_id INTEGER NOT NULL,
	mode TEXT NOT NULL CHECK (mode IN ('exploit', 'explore')),
	-- The chance the pick gave the worker it chose, in millionths.
	p_ppm INTEGER NOT NULL CHECK (p_ppm BETWEEN 0 AND 1000000),
	area TEXT CHECK (area GLOB '[0-9][0-9][0-9][0-9][0-9]'),
	occurred_at INTEGER NOT NULL,
	-- panel_core::routing::Why, as journaled.
	why TEXT NOT NULL CHECK (json_valid(why) AND json_type(why) = 'object')
) STRICT;

CREATE INDEX routing_picks_by_calendar ON routing_picks (calendar_id, occurred_at);
CREATE INDEX routing_picks_by_lead ON routing_picks (brand_id, lead_id, occurred_at);
