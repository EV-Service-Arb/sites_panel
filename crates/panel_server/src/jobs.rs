//! A job as its worker reports it, and the operator's calls on it ([`panel::job`]), under
//! `/api/v1`: the worker's own (`sa:sites:jobs:own`), and the operator's on a lead.

use std::sync::Arc;

use axum::{
	Extension, Json,
	body::Bytes,
	extract::{FromRequest, Request, State},
	http::{Method, header},
	response::IntoResponse,
};
use ev_lib::api::{
	Body, GenContext, Ids, JsonSchema, OperationInput, OperationOutput, Params, Refusal, Refuses, Upserted,
	openapi::{MediaType, Operation, ReferenceOr, RequestBody, Response, SchemaObject, StatusCode},
	schemars::json_schema,
};
use jiff::Timestamp;
use panel::{Panel, job::PhotoError};
use panel_core::{
	booking::{NoShowDecision, PhotoRole, Step},
	fact::PaymentMethod,
	ids::LeadId,
};
use sa_auth::{Gate, Jobs, Leads, Pii as SeesPii};
use sa_wire::ids::BrandId;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
	api::{ApiResult, Caller, Code, Currency, Journaled, LeadPath, RequiredIdempotencyKey, recorded},
	http::ApiRoute,
	photos::Photos,
	stripe::Stripe,
};

type Store = Extension<Arc<Photos>>;
type MaybeStripe = Option<Extension<Arc<Stripe>>>;

/// The purge pass: every hour, the photos past their retention and the uploads never journaled
/// go, until `shutdown`.
pub async fn purge_photos(panel: Panel, photos: Arc<Photos>, shutdown: tokio::sync::watch::Receiver<bool>) {
	crate::every(std::time::Duration::from_secs(3600), shutdown, "purging the jobs' photos", || async {
		let n = panel.purge_photos(photos.as_ref(), Timestamp::now()).await?;
		if n > 0 {
			tracing::info!(n, "jobs' photos purged");
		}
		Ok(())
	})
	.await;
}

pub(crate) fn routes() -> Vec<ApiRoute> {
	use Method as M;
	let own = Gate::USER.needs(Jobs::Own);
	let edit = Gate::USER.needs(Leads::Edit);
	vec![
		ApiRoute::new(M::POST, "/jobs/{brand}/{lead}/progress", own, progress),
		ApiRoute::new(M::POST, "/jobs/{brand}/{lead}/called", own, called),
		ApiRoute::new(M::POST, "/jobs/{brand}/{lead}/photos", own, add_photo),
		ApiRoute::new(M::GET, "/jobs/{brand}/{lead}/photos/{photo}", own, job_photo),
		ApiRoute::new(M::POST, "/jobs/{brand}/{lead}/payment", own, job_payment),
		ApiRoute::new(M::GET, "/leads/{brand}/{lead}/photos/{photo}", Gate::USER.needs(SeesPii::See), lead_photo),
		ApiRoute::new(M::POST, "/leads/{brand}/{lead}/booking/hold", edit, extend_hold),
		ApiRoute::new(M::POST, "/leads/{brand}/{lead}/booking/no_show", edit, decide_no_show),
	]
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "JobProgress")]
struct ProgressBody {
	step: Step,
	/// On the way: minutes until there, 1–600. On site: absent.
	eta_minutes: Option<u32>,
}

/// The caller is on the way to a job of theirs, or on site (`booking.progressed`).
///
/// 404 for a lead not theirs; 409 `not_booked`, `arrived` (on site already); 400 for an ETA
/// on site, or none on the way.
async fn progress(State(panel): State<Panel>, caller: Caller, Ids(LeadPath { brand, lead }): Ids<LeadPath>, Body(b): Body<ProgressBody>) -> ApiResult<Json<Journaled>> {
	panel.bind_worker(caller.user_id, &caller.email, caller.email_verified).await?;
	let id = panel.progress_job(caller.by, caller.user_id, &brand, &lead, b.step, b.eta_minutes, Timestamp::now()).await?;
	Ok(Json(Journaled { event_id: id.raw() }))
}

/// The caller called the customer of a job of theirs (`booking.called`).
///
/// 404 for a lead not theirs; 409 `not_booked`.
async fn called(State(panel): State<Panel>, caller: Caller, Ids(LeadPath { brand, lead }): Ids<LeadPath>) -> ApiResult<Json<Journaled>> {
	panel.bind_worker(caller.user_id, &caller.email, caller.email_verified).await?;
	let id = panel.called_job(caller.by, caller.user_id, &brand, &lead, Timestamp::now()).await?;
	Ok(Json(Journaled { event_id: id.raw() }))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PhotoQuery {
	role: PhotoRole,
}

#[derive(JsonSchema, Serialize)]
#[schemars(rename = "JobPhotoAdded")]
struct PhotoAdded {
	photo_id: Uuid,
}

/// A photo's bytes, `image/jpeg`.
struct Jpeg(Bytes);

impl<S: Send + Sync> FromRequest<S> for Jpeg {
	type Rejection = Refusal<Code>;

	async fn from_request(req: Request, state: &S) -> Result<Self, Refusal<Code>> {
		if req.headers().get(header::CONTENT_TYPE).is_none_or(|v| v != "image/jpeg") {
			return Err(Refusal::new(Code::BadRequest, "a photo is sent as image/jpeg"));
		}
		Bytes::from_request(req, state).await.map(Self).map_err(|e| Refusal::new(Code::BadRequest, e.body_text()))
	}
}

fn jpeg_media() -> MediaType {
	MediaType {
		schema: Some(SchemaObject {
			json_schema: json_schema!({"type": "string", "format": "binary"}),
			example: None,
			external_docs: None,
		}),
		..Default::default()
	}
}

impl OperationInput for Jpeg {
	fn operation_input(_: &mut GenContext, op: &mut Operation) {
		let mut body = RequestBody {
			required: true,
			..Default::default()
		};
		body.content.insert("image/jpeg".into(), jpeg_media());
		op.request_body = Some(ReferenceOr::Item(body));
	}
}

/// A photo, opened.
struct Photo(Vec<u8>);

impl IntoResponse for Photo {
	fn into_response(self) -> axum::response::Response {
		([(header::CONTENT_TYPE, "image/jpeg"), (header::CACHE_CONTROL, "private, max-age=86400, immutable")], self.0).into_response()
	}
}

impl OperationOutput for Photo {
	type Inner = Vec<u8>;

	fn operation_response(_: &mut GenContext, _: &mut Operation) -> Option<Response> {
		let mut r = Response {
			description: "The photo, a JPEG without its metadata.".into(),
			..Default::default()
		};
		r.content.insert("image/jpeg".into(), jpeg_media());
		Some(r)
	}

	fn inferred_responses(ctx: &mut GenContext, op: &mut Operation) -> Vec<(Option<StatusCode>, Response)> {
		Self::operation_response(ctx, op).map(|r| (Some(StatusCode::Code(200)), r)).into_iter().collect()
	}
}

/// A photo of a job of the caller's (`booking.photo_added`): `before`, the `work` done, or the
/// `door` of a no-show; a JPEG of at most 1 MiB, its metadata dropped, kept sealed 120 days.
///
/// 404 for a lead not theirs; 409 `not_booked`, `photo_limit` (12 a job); 400 for anything
/// but a JPEG.
async fn add_photo(
	State(panel): State<Panel>,
	Extension(photos): Store,
	caller: Caller,
	Ids(LeadPath { brand, lead }): Ids<LeadPath>,
	Params(q): Params<PhotoQuery>,
	Jpeg(bytes): Jpeg,
) -> ApiResult<Json<PhotoAdded>> {
	panel.bind_worker(caller.user_id, &caller.email, caller.email_verified).await?;
	let id = panel
		.add_photo(photos.as_ref(), caller.by, caller.user_id, &brand, &lead, q.role, &bytes, Timestamp::now())
		.await?;
	Ok(Json(PhotoAdded { photo_id: id }))
}

/// `{brand}/{lead}/photos/{photo}`.
#[derive(Deserialize, JsonSchema)]
struct PhotoPath {
	brand: BrandId,
	lead: LeadId,
	photo: Uuid,
}

fn photo_refusal(e: PhotoError) -> Refusal<Code> {
	match e {
		PhotoError::NotFound => Refusal::new(Code::NotFound, "not found"),
		PhotoError::Gone => Refusal::new(Code::Gone, e.to_string()),
		PhotoError::Internal(e) => Code::refusal(e),
	}
}

/// A photo of a job of the caller's.
///
/// 404 for a lead not theirs or a photo not of it; 410 `gone` past its retention.
async fn job_photo(State(panel): State<Panel>, Extension(photos): Store, caller: Caller, Ids(PhotoPath { brand, lead, photo }): Ids<PhotoPath>) -> ApiResult<Photo> {
	panel.photo(photos.as_ref(), &brand, &lead, photo, Some(caller.user_id)).await.map(Photo).map_err(photo_refusal)
}

/// A photo of a lead's job, for a caller who sees what the customer left.
///
/// 404 for a photo not of the lead; 410 `gone` past its retention.
async fn lead_photo(State(panel): State<Panel>, Extension(photos): Store, Ids(PhotoPath { brand, lead, photo }): Ids<PhotoPath>) -> ApiResult<Photo> {
	panel.photo(photos.as_ref(), &brand, &lead, photo, None).await.map(Photo).map_err(photo_refusal)
}

/// How a worker was paid.
#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(rename = "JobPaymentMethod")]
enum Paid {
	Cash,
	Card,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "JobPayment")]
struct JobPaymentBody {
	/// What the customer paid, minor units, 1 to 10^10.
	amount: i64,
	currency: Currency,
	method: Paid,
}

/// What the customer paid the caller for a done job of theirs (`payment.received`), our
/// commission at their share in the job's calendar.
///
/// 404 for a lead not theirs; 409 `not_done`, `commission_unsaid` (no share agreed yet),
/// `no_calendar`; 400 for a currency the calendar does not count in.
async fn job_payment(State(panel): State<Panel>, caller: Caller, Ids(LeadPath { brand, lead }): Ids<LeadPath>, Body(b): Body<JobPaymentBody>) -> ApiResult<Json<Journaled>> {
	if b.amount <= 0 {
		return Err(Refusal::new(Code::BadRequest, "amount is at least 1"));
	}
	let method = match b.method {
		Paid::Cash => PaymentMethod::Cash,
		Paid::Card => PaymentMethod::Card,
	};
	let amount = crate::api::amount("amount", b.amount)?;
	panel.bind_worker(caller.user_id, &caller.email, caller.email_verified).await?;
	let id = panel
		.job_payment(caller.by, caller.user_id, &brand, &lead, amount, <&str>::from(b.currency), method, Timestamp::now())
		.await?;
	Ok(Json(Journaled { event_id: id.raw() }))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "HoldExtension")]
struct HoldBody {
	hold_until: Timestamp,
}

/// Holds a slot longer for its deposit (`booking.hold_extended`): past its hold now, before its
/// start, at most 23 hours ahead.
///
/// 409 `not_held` for a slot not held, or its hold lapsed; 400 for a time outside those.
async fn extend_hold(State(panel): State<Panel>, caller: Caller, Ids(LeadPath { brand, lead }): Ids<LeadPath>, Body(b): Body<HoldBody>) -> ApiResult<Json<Journaled>> {
	let id = panel.extend_hold(caller.by, &brand, &lead, b.hold_until, Timestamp::now()).await?;
	Ok(Json(Journaled { event_id: id.raw() }))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "NoShowDecision")]
struct NoShowBody {
	decision: NoShowDecision,
}

/// Decides a no-show (`booking.no_show_decided`): `close` it, a deposit kept, or `refund` its
/// deposit (Stripe first, then `booking.refunded` with the decision). A rebook is an assign.
///
/// 409 `not_no_show`, `already_decided`, `no_deposit` (a refund of none); 503
/// `payments_unavailable` for a refund without Stripe.
async fn decide_no_show(
	State(panel): State<Panel>,
	stripe: MaybeStripe,
	caller: Caller,
	Ids(LeadPath { brand, lead }): Ids<LeadPath>,
	RequiredIdempotencyKey(key): RequiredIdempotencyKey,
	Body(b): Body<NoShowBody>,
) -> ApiResult<Upserted<Journaled>> {
	let now = Timestamp::now();
	let done = match b.decision {
		NoShowDecision::Close => panel.close_no_show_once(caller.by, &brand, &lead, &key, now).await?,
		NoShowDecision::Refund => {
			let Some(Extension(stripe)) = stripe else {
				return Err(Refusal::new(Code::PaymentsUnavailable, "no Stripe account is configured"));
			};
			panel.refund_no_show_once(stripe.as_ref(), caller.by, &brand, &lead, &key, now).await?
		}
	};
	Ok(recorded(done, |e| Journaled { event_id: e.raw() }))
}
