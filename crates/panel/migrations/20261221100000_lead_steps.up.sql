-- A waiting lead is told at each step of sa_alerts::LEAD_STEPS: its claim climbs them, the reminder
-- claimed before being the last. A note says its step, the earlier notes it settles, and a job's
-- worker.
ALTER TABLE fanout ADD COLUMN step INTEGER;
UPDATE fanout SET step = 4 WHERE rule = 'contact_overdue';

CREATE TABLE notifications_new (
	seq INTEGER PRIMARY KEY AUTOINCREMENT,
	rule TEXT NOT NULL CHECK (rule IN ('new_lead', 'contact_overdue', 'lead_taken', 'job', 'payment_received', 'booked', 'invoice_paid', 'invoice_lost', 'calendar_lost')),
	event_id BLOB NOT NULL CHECK (length(event_id) = 16),
	created_at INTEGER NOT NULL,
	brand_id TEXT,
	lead_id TEXT,
	buttons TEXT NOT NULL CHECK (json_valid(buttons) AND json_type(buttons) = 'array'),
	skip_user BLOB CHECK (length(skip_user) = 16),
	texts_sealed BLOB NOT NULL,
	data_key_fp BLOB NOT NULL CHECK (length(data_key_fp) = 32),
	step INTEGER CHECK (step BETWEEN 1 AND 4),
	settles TEXT NOT NULL CHECK (json_valid(settles) AND json_type(settles) = 'array'),
	person BLOB CHECK (length(person) = 16),
	UNIQUE (rule, event_id),
	CHECK (lead_id IS NULL OR brand_id IS NOT NULL),
	CHECK ((step IS NOT NULL) = (rule = 'contact_overdue')),
	CHECK ((person IS NOT NULL) = (rule = 'job'))
) STRICT;

INSERT INTO notifications_new (seq, rule, event_id, created_at, brand_id, lead_id, buttons, skip_user, texts_sealed, data_key_fp, step, settles)
SELECT seq, rule, event_id, created_at, brand_id, lead_id, buttons, skip_user, texts_sealed, data_key_fp, CASE rule WHEN 'contact_overdue' THEN 4 END, '[]' FROM notifications;
DELETE FROM sqlite_sequence WHERE name = 'notifications_new';
UPDATE sqlite_sequence SET name = 'notifications_new' WHERE name = 'notifications';
DROP TABLE notifications;
ALTER TABLE notifications_new RENAME TO notifications;
CREATE INDEX notifications_by_time ON notifications (created_at);
