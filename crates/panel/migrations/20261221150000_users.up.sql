-- Who the conductor's assertions said each user is, as last seen: the reads name operators by it.
CREATE TABLE users (
	id BLOB PRIMARY KEY CHECK (length(id) = 16),
	-- NULL: seen only acting in another's account, where the assertion names no one.
	name TEXT CHECK (name IS NULL OR length(trim(name)) > 0),
	email TEXT NOT NULL,
	seen_at INTEGER NOT NULL
) STRICT;
