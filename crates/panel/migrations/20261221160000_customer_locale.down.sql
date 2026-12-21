-- A panel from before refuses a lead.created carrying a locale: none may be journaled.
CREATE TEMP TABLE no_locale (
	n INTEGER NOT NULL CHECK (n = 0)
);
INSERT INTO no_locale SELECT count(*) FROM events
WHERE type = 'lead.created' AND json_extract(properties, '$.locale') IS NOT NULL;
DROP TABLE no_locale;

DROP INDEX events_brand_declared;
ALTER TABLE leads DROP COLUMN locale;
