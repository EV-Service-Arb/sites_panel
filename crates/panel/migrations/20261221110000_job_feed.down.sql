DROP TABLE feed_seqs;
DROP INDEX leads_by_job_seq;
ALTER TABLE leads DROP COLUMN job_seq;
