-- What a worker's texts to the customer are written from: the language of the page its lead was
-- sent from (lead.created's locale), and the brand's name as its landing last declared it
-- (brand.declared), read from the journal.
ALTER TABLE leads ADD COLUMN locale TEXT CHECK (locale GLOB '[a-z][a-z]');

CREATE INDEX events_brand_declared ON events (brand_id, occurred_at, id) WHERE type = 'brand.declared' AND status = 'registered';
