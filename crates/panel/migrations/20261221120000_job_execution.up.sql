-- A lead's deposit held, a worker's progress on a booked job and an operator's call on a no-show, folded from the
-- journal like every booking column; a payment's method; a worker's share agreed per calendar;
-- the photos of jobs, their bytes sealed in object storage.
ALTER TABLE leads ADD COLUMN booking_progress TEXT CHECK (booking_progress IN ('on_the_way', 'on_site'));
ALTER TABLE leads ADD COLUMN booking_progress_at INTEGER;
ALTER TABLE leads ADD COLUMN booking_eta_at INTEGER;
ALTER TABLE leads ADD COLUMN booking_no_show_decision TEXT CHECK (booking_no_show_decision IN ('close', 'refund'));
ALTER TABLE leads ADD COLUMN booking_deposit_ref TEXT;
ALTER TABLE leads ADD COLUMN booking_deposit_cents INTEGER CHECK (booking_deposit_cents > 0);
ALTER TABLE leads ADD COLUMN booking_deposit_currency TEXT;
ALTER TABLE payments ADD COLUMN method TEXT CHECK (method IN ('cash', 'card', 'stripe'));
ALTER TABLE calendar_workers ADD COLUMN commission_bp INTEGER CHECK (commission_bp BETWEEN 0 AND 10000);
CREATE TABLE job_photos (
	id BLOB PRIMARY KEY,
	brand_id TEXT NOT NULL,
	lead_id TEXT NOT NULL,
	worker_id INTEGER NOT NULL REFERENCES workers (id),
	role TEXT NOT NULL CHECK (role IN ('before', 'work', 'door')),
	object_key TEXT NOT NULL UNIQUE,
	bytes INTEGER NOT NULL CHECK (bytes > 0),
	data_key_fp BLOB NOT NULL,
	uploaded_at INTEGER NOT NULL,
	journaled INTEGER NOT NULL CHECK (journaled IN (0, 1)),
	purged_at INTEGER
) STRICT;
CREATE INDEX job_photos_by_lead ON job_photos (brand_id, lead_id);
CREATE INDEX job_photos_by_upload ON job_photos (uploaded_at) WHERE purged_at IS NULL;
