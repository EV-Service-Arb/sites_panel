-- Back to before routing. Refused while the journal holds a lead.created with a postal code or a
-- booking.assigned with its why: the build this goes back to refuses both, and its rebuild would
-- drop them from the projections.

CREATE TEMP TABLE no_routing (
	n INTEGER NOT NULL CHECK (n = 0)
);
INSERT INTO no_routing SELECT count(*) FROM events
WHERE (type = 'lead.created' AND json_extract(properties, '$.postal_code') IS NOT NULL)
	OR (type = 'lead.created' AND json_extract(properties, '$.postalCode') IS NOT NULL)
	OR (type = 'booking.assigned' AND json_extract(properties, '$.routing') IS NOT NULL);
DROP TABLE no_routing;

DROP TABLE routing_picks;

CREATE TABLE calendar_workers_old (
	calendar_id INTEGER NOT NULL REFERENCES calendars (id),
	worker_id INTEGER NOT NULL REFERENCES workers (id),
	hours TEXT NOT NULL CHECK (json_valid(hours) AND json_type(hours) = 'array'),
	time_off TEXT NOT NULL CHECK (json_valid(time_off) AND json_type(time_off) = 'array'),
	active INTEGER NOT NULL CHECK (active IN (0, 1)),
	updated_at INTEGER NOT NULL,
	PRIMARY KEY (calendar_id, worker_id)
) STRICT;

INSERT INTO calendar_workers_old (calendar_id, worker_id, hours, time_off, active, updated_at)
SELECT calendar_id, worker_id, hours, time_off, active, updated_at FROM calendar_workers;

DROP TABLE calendar_workers;
ALTER TABLE calendar_workers_old RENAME TO calendar_workers;

CREATE INDEX calendar_workers_by_worker ON calendar_workers (worker_id);

UPDATE calendars SET settings = json_remove(settings, '$.routing');

DROP VIEW reporting_leads;

CREATE VIEW reporting_leads AS
SELECT brand_id, lead_id, location_id, job_id, stage, channel, manual, suspect,
	created_at, contacted_at, quoted_at, won_at, completed_at, paid_at, lost_at, lost_reason, last_event_at,
	flow, quoted_cents, pricing_valid_from, estimate_inputs,
	message_ref, messaged_at, messaged_channel
FROM leads;

DROP INDEX leads_by_area;
ALTER TABLE leads DROP COLUMN postal_code;
