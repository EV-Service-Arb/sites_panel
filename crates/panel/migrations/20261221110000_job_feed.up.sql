-- The jobs feed (/api/conductor/jobs): a lead moves to its end each time its job changes. The count
-- is never reset, so a rebuild sends again rather than skips.
ALTER TABLE leads ADD COLUMN job_seq INTEGER;
CREATE UNIQUE INDEX leads_by_job_seq ON leads (job_seq) WHERE job_seq IS NOT NULL;
CREATE TABLE feed_seqs (
	feed TEXT PRIMARY KEY,
	n INTEGER NOT NULL
) STRICT;
UPDATE leads SET job_seq = (
	SELECT count(*) FROM leads p WHERE p.booking_worker IS NOT NULL AND (p.brand_id, p.lead_id) <= (leads.brand_id, leads.lead_id)
) WHERE booking_worker IS NOT NULL;
INSERT INTO feed_seqs (feed, n) SELECT 'jobs', coalesce(max(job_seq), 0) FROM leads;
