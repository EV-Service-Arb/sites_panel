-- Back to communes as names. Refused while any commune has a postal code: it would be lost.

CREATE TEMP TABLE no_postal_codes (
	n INTEGER NOT NULL CHECK (n = 0)
);
INSERT INTO no_postal_codes SELECT count(*) FROM (
	SELECT settings AS s FROM place_settings
	UNION ALL SELECT before FROM place_changes
	UNION ALL SELECT after FROM place_changes
), json_each(s, '$.serviceArea')
WHERE json_type(s, '$.serviceArea') = 'array' AND json_array_length(value, '$.postalCodes') > 0;
DROP TABLE no_postal_codes;

UPDATE place_settings SET settings = json_set(settings, '$.serviceArea', (
	SELECT json_group_array(json_extract(value, '$.name'))
	FROM (SELECT value FROM json_each(settings, '$.serviceArea') ORDER BY key)
))
WHERE json_type(settings, '$.serviceArea') = 'array';

DROP TRIGGER place_changes_no_update;
UPDATE place_changes SET before = json_set(before, '$.serviceArea', (
	SELECT json_group_array(json_extract(value, '$.name'))
	FROM (SELECT value FROM json_each(before, '$.serviceArea') ORDER BY key)
))
WHERE json_type(before, '$.serviceArea') = 'array';
UPDATE place_changes SET after = json_set(after, '$.serviceArea', (
	SELECT json_group_array(json_extract(value, '$.name'))
	FROM (SELECT value FROM json_each(after, '$.serviceArea') ORDER BY key)
))
WHERE json_type(after, '$.serviceArea') = 'array';
CREATE TRIGGER place_changes_no_update BEFORE UPDATE ON place_changes
BEGIN
	SELECT RAISE(ABORT, 'place_changes is append-only: UPDATE refused');
END;
