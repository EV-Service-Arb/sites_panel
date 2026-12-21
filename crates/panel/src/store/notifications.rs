//! The notes the conductor's Telegram reads: the fan-out's candidates and claims, the notes
//! themselves, and what each source key last sent. Every timestamp is the caller's `now`.

use eyre::WrapErr;
use jiff::Timestamp;
use panel_core::{fact::LeadSuspect, invoice::InvoiceState};
use sa_alerts::Rule;
use sqlx::{SqliteConnection, types::Json};
use uuid::Uuid;

use super::{from_db, to_db};

type LeadCandidateDb = (
	Uuid,
	String,
	String,
	Option<String>,
	Option<i64>,
	Option<Vec<u8>>,
	Option<Vec<u8>>,
	Option<String>,
	Option<String>,
);

/// A lead's creation not yet fanned out for `rule`, with its sealed PII.
#[derive(Clone, Debug)]
pub struct LeadCandidate {
	pub event_id: Uuid,
	pub brand_id: String,
	pub lead_id: String,
	pub location_id: Option<String>,
	pub created_at: Option<Timestamp>,
	pub pii: Option<(Vec<u8>, Vec<u8>)>,
	/// The panel user who typed the lead in (its creation of kind `panel`), if one did.
	pub entered_by: Option<Uuid>,
	/// Why the landing's antispam doubted it; `None` for an ordinary lead.
	pub suspect: Option<LeadSuspect>,
}

/// Leads whose creation (the one that counts: the first journaled) arrived at or after
/// `since`, still waiting for their first contact, and not yet told of.
pub async fn new_leads(conn: &mut SqliteConnection, since: Timestamp, limit: i64) -> eyre::Result<Vec<LeadCandidate>> {
	let rows: Vec<LeadCandidateDb> = sqlx::query_as(
		"SELECT e.id, l.brand_id, l.lead_id, l.location_id, l.created_at, e.pii_sealed, e.data_key_fp, \
		 CASE WHEN e.source_kind = 'panel' THEN e.source_id END, l.suspect \
		 FROM events e JOIN leads l ON l.brand_id = e.brand_id AND l.lead_id = e.lead_id \
		 WHERE e.type = 'lead.created' AND e.status = 'registered' AND e.received_at >= $1 AND l.stage = 'created' \
		 AND NOT EXISTS (SELECT 1 FROM events f WHERE f.brand_id = e.brand_id AND f.lead_id = e.lead_id AND f.type = 'lead.created' \
		                 AND f.status = 'registered' AND (f.received_at, f.id) < (e.received_at, e.id)) \
		 AND NOT EXISTS (SELECT 1 FROM fanout t WHERE t.rule = 'new_lead' AND t.event_id = e.id) \
		 ORDER BY e.received_at, e.id LIMIT $2",
	)
	.bind(to_db(since))
	.bind(limit)
	.fetch_all(&mut *conn)
	.await
	.wrap_err("finding new leads to tell of")?;
	rows.into_iter().map(lead_candidate).collect()
}

/// Leads created at or after `since` and still not contacted that reached a step not yet claimed:
/// `steps`, when each is reached by a lead created then, latest first. Keyed by their creation
/// event, with the step reached. A lead the antispam doubted is told of once, as such, and never
/// chased: its SLA is nobody's promise.
pub async fn waiting_leads(conn: &mut SqliteConnection, since: Timestamp, steps: &[Timestamp], limit: i64) -> eyre::Result<Vec<(LeadCandidate, u8)>> {
	type Row = (
		Uuid,
		String,
		String,
		Option<String>,
		Option<i64>,
		Option<Vec<u8>>,
		Option<Vec<u8>>,
		Option<String>,
		Option<String>,
		u8,
	);
	let rows: Vec<Row> = sqlx::query_as(
		"SELECT * FROM ( \
		   SELECT c.id, l.brand_id, l.lead_id, l.location_id, l.created_at, c.pii_sealed, c.data_key_fp, \
		   CASE WHEN c.source_kind = 'panel' THEN c.source_id END, l.suspect, \
		   (SELECT count(*) FROM json_each($2) s WHERE l.created_at <= s.value) AS reached FROM leads l \
		   JOIN events c ON c.id = ( \
		     SELECT e.id FROM events e \
		     WHERE e.brand_id = l.brand_id AND e.lead_id = l.lead_id AND e.type = 'lead.created' AND e.status = 'registered' \
		     ORDER BY e.received_at, e.id LIMIT 1 \
		   ) \
		   WHERE l.stage = 'created' AND l.contacted_at IS NULL AND l.created_at >= $1 AND l.suspect IS NULL \
		 ) w WHERE w.reached > 0 \
		 AND NOT EXISTS (SELECT 1 FROM fanout t WHERE t.rule = 'contact_overdue' AND t.event_id = w.id AND t.step >= w.reached) \
		 ORDER BY w.created_at LIMIT $3",
	)
	.bind(to_db(since))
	.bind(Json(steps.iter().map(|at| to_db(*at)).collect::<Vec<_>>()))
	.bind(limit)
	.fetch_all(&mut *conn)
	.await
	.wrap_err("finding leads still waiting")?;
	rows.into_iter()
		.map(|(id, brand, lead, location, created, pii, fp, by, suspect, reached)| Ok((lead_candidate((id, brand, lead, location, created, pii, fp, by, suspect))?, reached)))
		.collect()
}

/// Leads told of as new at or after `since` that no longer wait for their first contact, not yet
/// told taken; with when they were contacted, if they were, and by whom when a person did.
pub async fn taken_leads(conn: &mut SqliteConnection, since: Timestamp, limit: i64) -> eyre::Result<Vec<(LeadCandidate, Option<Timestamp>, Option<Uuid>)>> {
	type Row = (
		Uuid,
		String,
		String,
		Option<String>,
		Option<i64>,
		Option<Vec<u8>>,
		Option<Vec<u8>>,
		Option<String>,
		Option<String>,
		Option<i64>,
		Option<String>,
	);
	let rows: Vec<Row> = sqlx::query_as(
		"SELECT c.id, l.brand_id, l.lead_id, l.location_id, l.created_at, c.pii_sealed, c.data_key_fp, \
		 CASE WHEN c.source_kind = 'panel' THEN c.source_id END, l.suspect, l.contacted_at, \
		 (SELECT CASE WHEN t.source_kind = 'panel' THEN t.source_id END FROM events t \
		  WHERE t.brand_id = l.brand_id AND t.lead_id = l.lead_id AND t.type = 'lead.contacted' AND t.status = 'registered' \
		  ORDER BY t.occurred_at, t.id LIMIT 1) FROM fanout n \
		 JOIN events c ON c.id = n.event_id \
		 JOIN leads l ON l.brand_id = c.brand_id AND l.lead_id = c.lead_id \
		 WHERE n.rule = 'new_lead' AND n.fanned_at >= $1 AND (l.stage <> 'created' OR l.contacted_at IS NOT NULL) \
		 AND NOT EXISTS (SELECT 1 FROM fanout t WHERE t.rule = 'lead_taken' AND t.event_id = c.id) \
		 ORDER BY n.fanned_at LIMIT $2",
	)
	.bind(to_db(since))
	.bind(limit)
	.fetch_all(&mut *conn)
	.await
	.wrap_err("finding leads taken")?;
	rows.into_iter()
		.map(|(id, brand, lead, location, created, pii, fp, by, suspect, contacted, taker)| {
			let taker = taker
				.map(|t| Uuid::parse_str(&t).wrap_err_with(|| format!("a panel event's source {t:?} is no user")))
				.transpose()?;
			Ok((
				lead_candidate((id, brand, lead, location, created, pii, fp, by, suspect))?,
				contacted.map(from_db).transpose()?,
				taker,
			))
		})
		.collect()
}

/// A payment not yet told of.
#[derive(Clone, Debug)]
pub struct PaymentCandidate {
	pub event_id: Uuid,
	pub brand_id: String,
	pub lead_id: String,
	pub billed: i64,
	pub commission: i64,
	pub currency: String,
}

/// Payments journaled at or after `since`, not yet told of.
pub async fn new_payments(conn: &mut SqliteConnection, since: Timestamp, limit: i64) -> eyre::Result<Vec<PaymentCandidate>> {
	let rows: Vec<(Uuid, String, String, i64, i64, String)> = sqlx::query_as(
		"SELECT p.event_id, p.brand_id, p.lead_id, p.billed, p.commission, p.currency FROM payments p JOIN events e ON e.id = p.event_id \
		 WHERE e.received_at >= $1 AND NOT EXISTS (SELECT 1 FROM fanout t WHERE t.rule = 'payment_received' AND t.event_id = p.event_id) \
		 ORDER BY e.received_at, e.id LIMIT $2",
	)
	.bind(to_db(since))
	.bind(limit)
	.fetch_all(&mut *conn)
	.await
	.wrap_err("finding payments to tell of")?;
	Ok(rows
		.into_iter()
		.map(|(event_id, brand_id, lead_id, billed, commission, currency)| PaymentCandidate {
			event_id,
			brand_id,
			lead_id,
			billed,
			commission,
			currency,
		})
		.collect())
}

/// A deposit refunded, not yet told of.
#[derive(Clone, Debug)]
pub struct RefundCandidate {
	pub event_id: Uuid,
	pub brand_id: String,
	pub lead_id: String,
	pub amount: i64,
	pub currency: String,
}

/// `booking.refunded` journaled at or after `since`, not yet told of (under `booked`).
pub async fn refunds_to_tell(conn: &mut SqliteConnection, since: Timestamp, limit: i64) -> eyre::Result<Vec<RefundCandidate>> {
	let rows: Vec<(Uuid, String, String, i64, String)> = sqlx::query_as(
		"SELECT e.id, e.brand_id, e.lead_id, json_extract(e.properties, '$.amountCents'), json_extract(e.properties, '$.currency') FROM events e \
		 WHERE e.type = 'booking.refunded' AND e.status = 'registered' AND e.received_at >= $1 \
		 AND NOT EXISTS (SELECT 1 FROM fanout t WHERE t.rule = 'booked' AND t.event_id = e.id) \
		 ORDER BY e.received_at, e.id LIMIT $2",
	)
	.bind(to_db(since))
	.bind(limit)
	.fetch_all(&mut *conn)
	.await
	.wrap_err("finding refunded deposits to tell of")?;
	Ok(rows
		.into_iter()
		.map(|(event_id, brand_id, lead_id, amount, currency)| RefundCandidate {
			event_id,
			brand_id,
			lead_id,
			amount,
			currency,
		})
		.collect())
}

/// An invoice settled and not yet told of: paid, or cancelled or expired.
#[derive(Clone, Debug)]
pub struct InvoiceCandidate {
	pub id: Uuid,
	pub amount: String,
	pub memo: String,
	pub state: InvoiceState,
}

/// Invoices paid (`paid_at`) or cancelled or expired (`settled_at`) at or after `since`, not yet
/// told of. Those that ended before `settled_at` was kept have none, and are never told.
pub async fn settled_invoices(conn: &mut SqliteConnection, since: Timestamp, limit: i64) -> eyre::Result<Vec<InvoiceCandidate>> {
	let rows: Vec<(Uuid, String, String, String)> = sqlx::query_as(
		"SELECT i.id, i.amount, i.memo, i.state FROM invoices i \
		 WHERE ((i.state = 'paid' AND i.paid_at >= $1) OR (i.state IN ('cancelled', 'expired') AND i.settled_at >= $1)) \
		 AND NOT EXISTS (SELECT 1 FROM fanout t WHERE t.event_id = i.id AND t.rule = CASE i.state WHEN 'paid' THEN 'invoice_paid' ELSE 'invoice_lost' END) \
		 ORDER BY coalesce(i.paid_at, i.settled_at), i.id LIMIT $2",
	)
	.bind(to_db(since))
	.bind(limit)
	.fetch_all(&mut *conn)
	.await
	.wrap_err("finding invoices to tell of")?;
	rows.into_iter()
		.map(|(id, amount, memo, state)| {
			Ok(InvoiceCandidate {
				id,
				amount,
				memo,
				state: InvoiceState::parse(&state).wrap_err_with(|| format!("invoice {id}"))?,
			})
		})
		.collect()
}

/// Whether `(rule, event_id)` was fanned out at or after `since`.
pub async fn told_since(conn: &mut SqliteConnection, rule: Rule, event_id: Uuid, since: Timestamp) -> eyre::Result<bool> {
	sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM fanout WHERE rule = $1 AND event_id = $2 AND fanned_at >= $3)")
		.bind(rule.as_ref())
		.bind(event_id)
		.bind(to_db(since))
		.fetch_one(&mut *conn)
		.await
		.wrap_err("looking for an earlier fan-out")
}

/// Marks `(rule, event_id)` as fanned out; `false` when it already was (by another replica).
pub async fn claim_fanout(conn: &mut SqliteConnection, rule: Rule, event_id: Uuid, now: Timestamp) -> eyre::Result<bool> {
	let done = sqlx::query("INSERT INTO fanout (rule, event_id, fanned_at) VALUES ($1, $2, $3) ON CONFLICT DO NOTHING")
		.bind(rule.as_ref())
		.bind(event_id)
		.bind(to_db(now))
		.execute(&mut *conn)
		.await
		.wrap_err("marking a fan-out")?
		.rows_affected();
	Ok(done == 1)
}

/// Moves a waiting lead's claim up to `step`; `false` when it already stood there or higher.
pub async fn claim_step(conn: &mut SqliteConnection, creation: Uuid, step: u8, now: Timestamp) -> eyre::Result<bool> {
	let done = sqlx::query(
		"INSERT INTO fanout (rule, event_id, fanned_at, step) VALUES ('contact_overdue', $1, $2, $3) \
		 ON CONFLICT (rule, event_id) DO UPDATE SET fanned_at = excluded.fanned_at, step = excluded.step WHERE fanout.step < excluded.step",
	)
	.bind(creation)
	.bind(to_db(now))
	.bind(step)
	.execute(&mut *conn)
	.await
	.wrap_err("moving a waiting lead's claim up")?
	.rows_affected();
	Ok(done == 1)
}

/// A note to append, its texts sealed.
pub struct NewNote<'a> {
	pub rule: Rule,
	pub event_id: Uuid,
	pub step: Option<u8>,
	pub settles: &'a [Uuid],
	pub person: Option<Uuid>,
	pub brand: Option<&'a str>,
	pub lead: Option<&'a str>,
	pub buttons: Vec<&'static str>,
	pub skip_user: Option<Uuid>,
	pub texts_sealed: &'a [u8],
	pub data_key_fp: [u8; 32],
}

/// Appends a note: its `seq` is the next one, in commit order (one writer).
pub async fn append(conn: &mut SqliteConnection, n: &NewNote<'_>, now: Timestamp) -> eyre::Result<()> {
	sqlx::query(
		"INSERT INTO notifications (rule, event_id, created_at, brand_id, lead_id, buttons, skip_user, texts_sealed, data_key_fp, step, settles, person) \
		 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
	)
	.bind(n.rule.as_ref())
	.bind(n.event_id)
	.bind(to_db(now))
	.bind(n.brand)
	.bind(n.lead)
	.bind(Json(&n.buttons))
	.bind(n.skip_user)
	.bind(n.texts_sealed)
	.bind(n.data_key_fp.as_slice())
	.bind(n.step)
	.bind(Json(n.settles))
	.bind(n.person)
	.execute(&mut *conn)
	.await
	.wrap_err("appending a note")?;
	Ok(())
}

/// A note as stored.
pub struct StoredNote {
	pub seq: i64,
	pub rule: String,
	pub event_id: Uuid,
	pub created_at: Timestamp,
	pub brand: Option<String>,
	pub lead: Option<(String, String)>,
	/// The GMB whose landing the lead's place is, not withdrawn.
	pub gmb: Option<i64>,
	pub buttons: Vec<String>,
	pub skip_user: Option<Uuid>,
	pub texts_sealed: Vec<u8>,
	pub data_key_fp: Vec<u8>,
	pub step: Option<u8>,
	pub settles: Vec<Uuid>,
	pub person: Option<Uuid>,
}

/// The notes after `after`, oldest first, at most `limit`.
pub async fn after(conn: &mut SqliteConnection, after: i64, limit: i64) -> eyre::Result<Vec<StoredNote>> {
	type Row = (
		i64,
		String,
		Uuid,
		i64,
		Option<String>,
		Option<String>,
		Json<Vec<String>>,
		Option<Uuid>,
		Vec<u8>,
		Vec<u8>,
		Option<i64>,
		Option<u8>,
		Json<Vec<Uuid>>,
		Option<Uuid>,
	);
	let rows: Vec<Row> = sqlx::query_as(
		"SELECT n.seq, n.rule, n.event_id, n.created_at, n.brand_id, n.lead_id, n.buttons, n.skip_user, n.texts_sealed, n.data_key_fp, p.gmb_id, n.step, n.settles, n.person \
		 FROM notifications n LEFT JOIN leads l ON l.brand_id = n.brand_id AND l.lead_id = n.lead_id \
		 LEFT JOIN places p ON p.brand_id = l.brand_id AND p.location_id = l.location_id AND NOT p.withdrawn \
		 WHERE n.seq > $1 ORDER BY n.seq LIMIT $2",
	)
	.bind(after)
	.bind(limit)
	.fetch_all(&mut *conn)
	.await
	.wrap_err("reading the notes")?;
	rows.into_iter()
		.map(
			|(seq, rule, event_id, created_at, brand, lead, Json(buttons), skip_user, texts_sealed, data_key_fp, gmb, step, Json(settles), person)| {
				Ok(StoredNote {
					seq,
					rule,
					event_id,
					created_at: from_db(created_at)?,
					lead: brand.clone().zip(lead),
					brand,
					gmb,
					buttons,
					skip_user,
					texts_sealed,
					data_key_fp,
					step,
					settles,
					person,
				})
			},
		)
		.collect()
}

/// Drops notes created before `notes_before` and claims made before `claims_before`. Looked for
/// first: a DELETE is told on the live bus whether or not it finds a row, and the fan-out asks
/// every 2 s.
pub async fn prune(conn: &mut SqliteConnection, notes_before: Timestamp, claims_before: Timestamp) -> eyre::Result<()> {
	let (notes, claims): (bool, bool) = sqlx::query_as("SELECT EXISTS (SELECT 1 FROM notifications WHERE created_at < $1), EXISTS (SELECT 1 FROM fanout WHERE fanned_at < $2)")
		.bind(to_db(notes_before))
		.bind(to_db(claims_before))
		.fetch_one(&mut *conn)
		.await
		.wrap_err("looking for what to prune")?;
	if notes {
		sqlx::query("DELETE FROM notifications WHERE created_at < $1")
			.bind(to_db(notes_before))
			.execute(&mut *conn)
			.await
			.wrap_err("pruning the notes")?;
	}
	if claims {
		sqlx::query("DELETE FROM fanout WHERE fanned_at < $1")
			.bind(to_db(claims_before))
			.execute(&mut *conn)
			.await
			.wrap_err("pruning the fan-out claims")?;
	}
	Ok(())
}

/// When each source key last had an event received: every key the journal names.
pub async fn received_by_key(conn: &mut SqliteConnection) -> eyre::Result<Vec<(String, Timestamp)>> {
	let rows: Vec<(String, i64)> = sqlx::query_as("SELECT key_id, max(received_at) FROM events WHERE key_id IS NOT NULL GROUP BY key_id ORDER BY key_id")
		.fetch_all(&mut *conn)
		.await
		.wrap_err("reading each key's last receipt")?;
	rows.into_iter().map(|(k, at)| Ok((k, from_db(at)?))).collect()
}

fn lead_candidate((event_id, brand_id, lead_id, location_id, created_at, pii, fp, entered_by, suspect): LeadCandidateDb) -> eyre::Result<LeadCandidate> {
	Ok(LeadCandidate {
		suspect: suspect
			.as_deref()
			.map(LeadSuspect::parse)
			.transpose()
			.wrap_err_with(|| format!("stored suspect mark of lead {brand_id}/{lead_id}"))?,
		event_id,
		brand_id,
		lead_id,
		location_id,
		created_at: created_at.map(from_db).transpose()?,
		pii: pii.zip(fp),
		// A panel event's source id is the user's concierge id; anything else names no one.
		entered_by: entered_by.and_then(|id| Uuid::parse_str(&id).ok()),
	})
}
