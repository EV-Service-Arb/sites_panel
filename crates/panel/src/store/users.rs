//! `users`: who the conductor's assertions said each user is, as last seen.

use eyre::WrapErr;
use jiff::Timestamp;
use sqlx::SqliteConnection;
use uuid::Uuid;

use super::to_db;

/// A user as last seen: their name (`None`: seen only acting in another's account) and email.
pub async fn seen(conn: &mut SqliteConnection, id: Uuid) -> eyre::Result<Option<(Option<String>, String)>> {
	sqlx::query_as("SELECT name, email FROM users WHERE id = $1")
		.bind(id)
		.fetch_optional(&mut *conn)
		.await
		.wrap_err("reading a user")
}

/// Keeps what an assertion said of a user; a name once seen stays when an assertion names none.
pub async fn saw(conn: &mut SqliteConnection, id: Uuid, name: Option<&str>, email: &str, at: Timestamp) -> eyre::Result<()> {
	sqlx::query(
		"INSERT INTO users (id, name, email, seen_at) VALUES ($1, $2, $3, $4) \
		 ON CONFLICT (id) DO UPDATE SET name = COALESCE(EXCLUDED.name, users.name), email = EXCLUDED.email, seen_at = EXCLUDED.seen_at",
	)
	.bind(id)
	.bind(name)
	.bind(email)
	.bind(to_db(at))
	.execute(&mut *conn)
	.await
	.wrap_err("keeping a user")?;
	Ok(())
}

/// What a read calls a user: their name, else the email they were seen under; `None`: never seen.
pub async fn name_of(conn: &mut SqliteConnection, id: Uuid) -> eyre::Result<Option<String>> {
	Ok(seen(conn, id).await?.map(|(name, email)| name.unwrap_or(email)))
}
