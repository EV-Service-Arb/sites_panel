-- The notes tell of an invoice settled and of a brand's calendar lost. `settled_at`: when the
-- panel took a cancelled or expired state (a paid one has `paid_at`); NULL for what ended before
-- it, which is never told. A note may be about a brand alone, so the table is made again for it
-- and for the rules' list; `seq` carries on from where it was.
ALTER TABLE invoices ADD COLUMN settled_at INTEGER;

CREATE TABLE notifications_new (
	seq INTEGER PRIMARY KEY AUTOINCREMENT,
	rule TEXT NOT NULL CHECK (rule IN ('new_lead', 'contact_overdue', 'payment_received', 'booked', 'invoice_paid', 'invoice_lost', 'calendar_lost')),
	event_id BLOB NOT NULL CHECK (length(event_id) = 16),
	created_at INTEGER NOT NULL,
	brand_id TEXT,
	lead_id TEXT,
	buttons TEXT NOT NULL CHECK (json_valid(buttons) AND json_type(buttons) = 'array'),
	skip_user BLOB CHECK (length(skip_user) = 16),
	texts_sealed BLOB NOT NULL,
	data_key_fp BLOB NOT NULL CHECK (length(data_key_fp) = 32),
	UNIQUE (rule, event_id),
	CHECK (lead_id IS NULL OR brand_id IS NOT NULL)
) STRICT;

INSERT INTO notifications_new SELECT * FROM notifications;
DELETE FROM sqlite_sequence WHERE name = 'notifications_new';
UPDATE sqlite_sequence SET name = 'notifications_new' WHERE name = 'notifications';
DROP TABLE notifications;
ALTER TABLE notifications_new RENAME TO notifications;
CREATE INDEX notifications_by_time ON notifications (created_at);
