ALTER TABLE invoices DROP COLUMN settled_at;

DELETE FROM notifications WHERE rule IN ('invoice_paid', 'invoice_lost', 'calendar_lost');
DELETE FROM fanout WHERE rule IN ('invoice_paid', 'invoice_lost', 'calendar_lost');

CREATE TABLE notifications_old (
	seq INTEGER PRIMARY KEY AUTOINCREMENT,
	rule TEXT NOT NULL CHECK (rule IN ('new_lead', 'contact_overdue', 'payment_received', 'booked')),
	event_id BLOB NOT NULL CHECK (length(event_id) = 16),
	created_at INTEGER NOT NULL,
	brand_id TEXT,
	lead_id TEXT,
	buttons TEXT NOT NULL CHECK (json_valid(buttons) AND json_type(buttons) = 'array'),
	skip_user BLOB CHECK (length(skip_user) = 16),
	texts_sealed BLOB NOT NULL,
	data_key_fp BLOB NOT NULL CHECK (length(data_key_fp) = 32),
	UNIQUE (rule, event_id),
	CHECK ((brand_id IS NULL) = (lead_id IS NULL))
) STRICT;

INSERT INTO notifications_old SELECT * FROM notifications;
DELETE FROM sqlite_sequence WHERE name = 'notifications_old';
UPDATE sqlite_sequence SET name = 'notifications_old' WHERE name = 'notifications';
DROP TABLE notifications;
ALTER TABLE notifications_old RENAME TO notifications;
CREATE INDEX notifications_by_time ON notifications (created_at);
