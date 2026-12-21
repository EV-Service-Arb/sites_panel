-- A commune of a place's service area carries its postal codes; the names stored so far take
-- theirs as not known yet. The history is rewritten too: a revert puts its settings back live.

UPDATE place_settings SET settings = json_set(settings, '$.serviceArea', (
	SELECT json_group_array(json_object('name', value, 'postalCodes', json('[]')))
	FROM (SELECT value FROM json_each(settings, '$.serviceArea') ORDER BY key)
))
WHERE json_type(settings, '$.serviceArea') = 'array';

DROP TRIGGER place_changes_no_update;
UPDATE place_changes SET before = json_set(before, '$.serviceArea', (
	SELECT json_group_array(json_object('name', value, 'postalCodes', json('[]')))
	FROM (SELECT value FROM json_each(before, '$.serviceArea') ORDER BY key)
))
WHERE json_type(before, '$.serviceArea') = 'array';
UPDATE place_changes SET after = json_set(after, '$.serviceArea', (
	SELECT json_group_array(json_object('name', value, 'postalCodes', json('[]')))
	FROM (SELECT value FROM json_each(after, '$.serviceArea') ORDER BY key)
))
WHERE json_type(after, '$.serviceArea') = 'array';
CREATE TRIGGER place_changes_no_update BEFORE UPDATE ON place_changes
BEGIN
	SELECT RAISE(ABORT, 'place_changes is append-only: UPDATE refused');
END;
