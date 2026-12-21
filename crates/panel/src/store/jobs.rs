//! A job's photos (`job_photos`: where each one's sealed bytes are, until they are purged) and
//! payments, as the worker's screen reads them.

use eyre::WrapErr;
use jiff::Timestamp;
use panel_core::{booking::PhotoRole, fact::PaymentMethod};
use sqlx::SqliteConnection;
use uuid::Uuid;

use super::{from_db, to_db};

type PhotoRow = (Uuid, i64, String, String, Vec<u8>, i64, Option<i64>);

/// A photo of a job, as `job_photos` keeps it.
#[derive(Clone, Debug)]
pub struct StoredPhoto {
	pub id: Uuid,
	pub worker: i64,
	pub role: PhotoRole,
	pub object_key: String,
	/// The `PANEL_DATA_KEY` it is sealed under.
	pub data_key_fp: Vec<u8>,
	pub uploaded_at: Timestamp,
	pub purged_at: Option<Timestamp>,
}

/// A payment of a lead, as the worker's screen shows it.
#[derive(Clone, Debug)]
pub struct StoredPayment {
	pub billed: i64,
	pub currency: String,
	pub method: Option<PaymentMethod>,
	pub at: Timestamp,
}

macro_rules! photo_select {
	() => {
		"SELECT id, worker_id, role, object_key, data_key_fp, uploaded_at, purged_at FROM job_photos "
	};
}

/// A photo's row, before its upload: not journaled until its event is.
#[expect(clippy::too_many_arguments, reason = "a row's fields, each named at the call site")]
pub async fn insert_photo(
	conn: &mut SqliteConnection,
	id: Uuid,
	brand: &str,
	lead: &str,
	worker: i64,
	role: PhotoRole,
	object_key: &str,
	bytes: usize,
	data_key_fp: &[u8],
	at: Timestamp,
) -> eyre::Result<()> {
	sqlx::query(
		"INSERT INTO job_photos (id, brand_id, lead_id, worker_id, role, object_key, bytes, data_key_fp, uploaded_at, journaled) \
		 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, 0)",
	)
	.bind(id)
	.bind(brand)
	.bind(lead)
	.bind(worker)
	.bind(role.as_str())
	.bind(object_key)
	.bind(i64::try_from(bytes).wrap_err("a photo's size")?)
	.bind(data_key_fp)
	.bind(to_db(at))
	.execute(&mut *conn)
	.await
	.wrap_err("recording a photo")?;
	Ok(())
}

/// A photo's event journaled: the upload stays. Again on a rebuild, to the same.
pub async fn journaled(conn: &mut SqliteConnection, brand: &str, lead: &str, id: Uuid) -> eyre::Result<()> {
	let done = sqlx::query("UPDATE job_photos SET journaled = 1 WHERE id = $1 AND brand_id = $2 AND lead_id = $3")
		.bind(id)
		.bind(brand)
		.bind(lead)
		.execute(&mut *conn)
		.await
		.wrap_err("marking a photo journaled")?;
	eyre::ensure!(done.rows_affected() == 1, "photo {id} of {brand}/{lead} journaled, never uploaded");
	Ok(())
}

/// One of a lead's journaled photos.
pub async fn photo(conn: &mut SqliteConnection, brand: &str, lead: &str, id: Uuid) -> eyre::Result<Option<StoredPhoto>> {
	let row: Option<PhotoRow> = sqlx::query_as(concat!(photo_select!(), "WHERE id = $1 AND brand_id = $2 AND lead_id = $3 AND journaled = 1"))
		.bind(id)
		.bind(brand)
		.bind(lead)
		.fetch_optional(&mut *conn)
		.await
		.wrap_err("reading a photo")?;
	row.map(photo_of).transpose()
}

/// A lead's photos, uploaded or journaled.
pub async fn count(conn: &mut SqliteConnection, brand: &str, lead: &str) -> eyre::Result<usize> {
	let n: i64 = sqlx::query_scalar("SELECT count(*) FROM job_photos WHERE brand_id = $1 AND lead_id = $2")
		.bind(brand)
		.bind(lead)
		.fetch_one(&mut *conn)
		.await
		.wrap_err("counting a job's photos")?;
	Ok(usize::try_from(n)?)
}

/// A lead's journaled photos, oldest first.
pub async fn photos(conn: &mut SqliteConnection, brand: &str, lead: &str) -> eyre::Result<Vec<StoredPhoto>> {
	let rows: Vec<PhotoRow> = sqlx::query_as(concat!(photo_select!(), "WHERE brand_id = $1 AND lead_id = $2 AND journaled = 1 ORDER BY uploaded_at, id"))
		.bind(brand)
		.bind(lead)
		.fetch_all(&mut *conn)
		.await
		.wrap_err("reading a job's photos")?;
	rows.into_iter().map(photo_of).collect()
}

/// The photos due to go at `now`: journaled past `kept`, or never journaled past `orphaned`.
/// `(photo, journaled)`.
pub async fn due(conn: &mut SqliteConnection, kept: Timestamp, orphaned: Timestamp, limit: i64) -> eyre::Result<Vec<(StoredPhoto, bool)>> {
	let rows: Vec<(Uuid, i64, String, String, Vec<u8>, i64, Option<i64>, bool)> = sqlx::query_as(
		"SELECT id, worker_id, role, object_key, data_key_fp, uploaded_at, purged_at, journaled = 1 FROM job_photos \
		 WHERE purged_at IS NULL AND ((journaled = 1 AND uploaded_at <= $1) OR (journaled = 0 AND uploaded_at <= $2)) \
		 ORDER BY uploaded_at LIMIT $3",
	)
	.bind(to_db(kept))
	.bind(to_db(orphaned))
	.bind(limit)
	.fetch_all(&mut *conn)
	.await
	.wrap_err("finding the photos due to go")?;
	rows.into_iter()
		.map(|(a, b, c, d, e, f, g, journaled)| Ok((photo_of((a, b, c, d, e, f, g))?, journaled)))
		.collect()
}

/// A journaled photo whose object is gone: its row stays, purged.
pub async fn mark_purged(conn: &mut SqliteConnection, id: Uuid, at: Timestamp) -> eyre::Result<()> {
	sqlx::query("UPDATE job_photos SET purged_at = $2 WHERE id = $1")
		.bind(id)
		.bind(to_db(at))
		.execute(&mut *conn)
		.await
		.wrap_err("marking a photo purged")?;
	Ok(())
}

/// An upload never journaled, its object gone.
pub async fn delete_orphan(conn: &mut SqliteConnection, id: Uuid) -> eyre::Result<()> {
	sqlx::query("DELETE FROM job_photos WHERE id = $1 AND journaled = 0")
		.bind(id)
		.execute(&mut *conn)
		.await
		.wrap_err("dropping an orphaned photo")?;
	Ok(())
}

/// A lead's payments, oldest first.
pub async fn payments(conn: &mut SqliteConnection, brand: &str, lead: &str) -> eyre::Result<Vec<StoredPayment>> {
	let rows: Vec<(i64, String, Option<String>, i64)> =
		sqlx::query_as("SELECT billed, currency, method, occurred_at FROM payments WHERE brand_id = $1 AND lead_id = $2 ORDER BY occurred_at, event_id")
			.bind(brand)
			.bind(lead)
			.fetch_all(&mut *conn)
			.await
			.wrap_err("reading a lead's payments")?;
	rows.into_iter()
		.map(|(billed, currency, method, at)| {
			Ok(StoredPayment {
				billed,
				currency,
				method: method.as_deref().map(PaymentMethod::parse).transpose().wrap_err("a stored payment's method")?,
				at: from_db(at)?,
			})
		})
		.collect()
}

fn photo_of((id, worker, role, object_key, data_key_fp, uploaded_at, purged_at): PhotoRow) -> eyre::Result<StoredPhoto> {
	Ok(StoredPhoto {
		id,
		worker,
		role: PhotoRole::parse(&role).wrap_err_with(|| format!("the stored role of photo {id}"))?,
		object_key,
		data_key_fp,
		uploaded_at: from_db(uploaded_at)?,
		purged_at: purged_at.map(from_db).transpose()?,
	})
}
