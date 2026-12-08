//! The calendars over HTTP (`panel::calendar`): the operators' calendars, workers and
//! appointments under `/api/v1`, a slot given or moved, a worker's own jobs (`sa:sites:jobs:own`),
//! and the landings' free starts under `/api/internal`, which has no assertion.
//!
//! ```text
//! GET /api/internal/brands/{brand}/locations/{slug}/slots?from=YYYY-MM-DD&days=1..31
//!     Slots; {} for a place in no calendar or unknown; 404 only when withdrawn; 400 for a query
//!     that is not one
//! ```

use std::{
	collections::{BTreeMap, HashMap},
	sync::Arc,
};

use axum::{
	Extension, Json,
	extract::{Path, Query, State},
	http::{Method, StatusCode},
	response::{IntoResponse, Response},
};
use ev_lib::api::{Body, Created, Ids, JsonSchema, Params, Refusal, Refuses, Upserted};
use eyre::WrapErr;
use jiff::{SignedDuration, Timestamp};
use panel::{
	Panel,
	calendar::{Appointment, CalendarError, CalendarView, LiveSlots, NewCalendar, NewMember, NewWorker},
	store::calendars::{StoredChange, StoredWorker},
};
use panel_core::{
	booking::{BookingStatus, Closed},
	calendar::{LIMITS, Settings, TimeOff},
	fact::LeadFlow,
	ids::{LeadId, LocationId},
	place::OpeningHours,
	pricing::InputId,
};
use sa_auth::{Gate, Jobs, Leads, Places, Work};
use sa_wire::ids::BrandId;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::{
	api::{ApiResult, Caller, Code, Currency, Gmbs, IdempotencyKey, Journaled, LeadBookingDto, LeadPath, pii, recorded},
	http::ApiRoute,
	places::editor,
};

/// The longest span an appointments or jobs read covers.
const MAX_WINDOW: SignedDuration = SignedDuration::from_hours(62 * 24);

/// What takes a deposit, when configured.
type MaybeStripe = Option<Extension<Arc<crate::stripe::Stripe>>>;

/// The due pass: every minute, the held slots whose hold lapsed are canceled, until `shutdown`.
pub async fn release_holds(panel: Panel, shutdown: tokio::sync::watch::Receiver<bool>) {
	crate::every(std::time::Duration::from_secs(60), shutdown, "releasing lapsed holds", || async {
		panel.release_lapsed_holds(Timestamp::now()).await.map(|_| ())
	})
	.await;
}

pub(crate) fn routes() -> Vec<ApiRoute> {
	use Method as M;
	let work = Gate::USER.needs(Work::Read);
	let edit = Gate::USER.needs(Places::Edit);
	let own = Gate::USER.needs(Jobs::Own);
	vec![
		ApiRoute::new(M::GET, "/calendars", work, list_calendars),
		ApiRoute::new(M::POST, "/calendars", edit, create_calendar),
		ApiRoute::new(M::GET, "/calendars/{id}", work, get_calendar),
		ApiRoute::new(M::PUT, "/calendars/{id}", edit, set_calendar),
		ApiRoute::new(M::DELETE, "/calendars/{id}", edit, delete_calendar),
		ApiRoute::new(M::GET, "/calendars/{id}/history", work, calendar_history),
		ApiRoute::new(M::PUT, "/calendars/{id}/workers/{worker}", edit, set_member),
		ApiRoute::new(M::GET, "/calendars/{id}/slots", work, free_starts),
		ApiRoute::new(M::GET, "/calendars/{id}/appointments", work, appointments),
		ApiRoute::new(M::GET, "/calendars/{id}/appointments/{brand}/{lead}/free", work, free_workers),
		ApiRoute::new(M::GET, "/workers", work, list_workers),
		ApiRoute::new(M::POST, "/workers", edit, add_worker),
		ApiRoute::new(M::GET, "/workers/{id}", work, get_worker),
		ApiRoute::new(M::PUT, "/workers/{id}", edit, set_worker),
		ApiRoute::new(M::POST, "/leads/{brand}/{lead}/booking/assign", Gate::USER.needs(Leads::Edit), assign),
		ApiRoute::new(M::GET, "/jobs", own, jobs),
		ApiRoute::new(M::POST, "/jobs/{brand}/{lead}/status", own, close_job),
	]
}

impl Refuses<CalendarError> for Code {
	fn refusal(e: CalendarError) -> Refusal<Self> {
		match e {
			CalendarError::NotFound => Refusal::new(Self::NotFound, "not found"),
			CalendarError::Conflict => Refusal::new(Self::Stale, e.to_string()),
			CalendarError::Invalid(fields) => {
				let said: Vec<String> = fields.iter().map(|(field, why)| format!("{field}: {why}")).collect();
				Refusal::new(Self::InvalidCalendar, said.join("; "))
			}
			CalendarError::PlaceTaken(_) => Refusal::new(Self::PlaceTaken, e.to_string()),
			CalendarError::NativeWithoutCalendar(_) => Refusal::new(Self::NativeWithoutCalendar, e.to_string()),
			CalendarError::EmailTaken => Refusal::new(Self::EmailTaken, e.to_string()),
			CalendarError::Internal(e) => Self::refusal(e),
		}
	}
}

/// A deposit in one of the currencies the panel takes money in, through Stripe.
fn prepay_taken(s: &Settings, stripe: &MaybeStripe) -> ApiResult<()> {
	match &s.prepay {
		Some(_) if stripe.is_none() => Err(Refusal::new(Code::PaymentsUnavailable, "settings.prepay: no Stripe account is configured to take it")),
		Some(p) if serde_json::from_value::<Currency>(json!(p.currency)).is_err() => Err(Refusal::new(Code::InvalidCalendar, "settings.prepay.currency: is not one of EUR, USD, GBP, AUD")),
		_ => Ok(()),
	}
}

/// A calendar: its places, how its slots are cut, and its workers.
#[derive(JsonSchema, Serialize)]
#[schemars(rename = "Calendar")]
struct CalendarDto {
	id: i64,
	brand: BrandId,
	name: String,
	/// IANA: what its workers' hours and its slots are local to.
	time_zone: String,
	settings: Settings,
	/// Its brand's places; a place is in one calendar at most.
	places: Vec<LocationId>,
	workers: Vec<MemberDto>,
	/// What a change must name as `expected_updated_at`.
	updated_at: Timestamp,
	updated_by: String,
	/// Whether the caller may change it.
	can_edit: bool,
}

/// A worker's standing in a calendar.
#[derive(JsonSchema, Serialize)]
#[schemars(rename = "CalendarWorker")]
struct MemberDto {
	worker_id: i64,
	name: String,
	/// Their week, in the calendar's time zone.
	hours: Vec<OpeningHours>,
	time_off: Vec<TimeOff>,
	/// Given slots.
	active: bool,
	/// What a change of it must name as `expected_updated_at`.
	updated_at: Timestamp,
}

fn calendar_dto(v: CalendarView, caller: &Caller) -> CalendarDto {
	let c = v.calendar;
	CalendarDto {
		id: c.id,
		brand: c.brand,
		name: c.name,
		time_zone: c.time_zone,
		settings: c.settings,
		places: c.places,
		workers: v
			.members
			.into_iter()
			.map(|m| MemberDto {
				worker_id: m.member.worker,
				name: m.name,
				hours: m.member.hours,
				time_off: m.member.time_off,
				active: m.member.active,
				updated_at: m.member.updated_at,
			})
			.collect(),
		updated_at: c.updated_at,
		updated_by: c.updated_by,
		can_edit: caller.permissions.may(Places::Edit),
	}
}

#[derive(JsonSchema, Serialize)]
#[schemars(rename = "Calendars")]
struct CalendarsDto {
	calendars: Vec<CalendarDto>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CalendarsQuery {
	gmb: Option<Gmbs>,
}

/// The calendars; with `gmb`, those holding a place linked to one of them.
async fn list_calendars(State(panel): State<Panel>, caller: Caller, Params(q): Params<CalendarsQuery>) -> ApiResult<Json<CalendarsDto>> {
	let calendars = panel.calendars(q.gmb.as_ref().map(|g| g.0.as_slice())).await?;
	Ok(Json(CalendarsDto {
		calendars: calendars.into_iter().map(|c| calendar_dto(c, &caller)).collect(),
	}))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "NewCalendar")]
struct CreateBody {
	brand: BrandId,
	/// One line, 1–80 characters.
	name: String,
	/// IANA, e.g. `Europe/Paris`.
	time_zone: String,
	settings: Settings,
	/// The brand's places, none in another calendar; registered if they were not.
	places: Vec<LocationId>,
}

/// A brand's new calendar. Every setting is said: there is no default.
///
/// 422 `invalid_calendar` naming every refused field; 409 `place_taken` for a place in another
/// calendar; 503 `payments_unavailable` for a deposit without Stripe.
async fn create_calendar(State(panel): State<Panel>, caller: Caller, stripe: MaybeStripe, Body(b): Body<CreateBody>) -> ApiResult<Created<CalendarDto>> {
	prepay_taken(&b.settings, &stripe)?;
	let new = NewCalendar {
		name: b.name,
		time_zone: b.time_zone,
		settings: b.settings,
		places: b.places,
	};
	let v = panel.create_calendar(&editor(&caller), &b.brand, new, Timestamp::now()).await?;
	Ok(Created(calendar_dto(v, &caller)))
}

/// `{id}`.
#[derive(Deserialize, JsonSchema)]
struct CalendarPath {
	id: i64,
}

/// A calendar and its workers.
async fn get_calendar(State(panel): State<Panel>, caller: Caller, Ids(CalendarPath { id }): Ids<CalendarPath>) -> ApiResult<Json<CalendarDto>> {
	let v = panel.calendar(id).await?.ok_or(Refusal::new(Code::NotFound, "not found"))?;
	Ok(Json(calendar_dto(v, &caller)))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "SetCalendar")]
struct SetBody {
	name: String,
	time_zone: String,
	settings: Settings,
	places: Vec<LocationId>,
	/// The `updated_at` read.
	expected_updated_at: Timestamp,
}

/// Replaces a calendar whole: name, time zone, settings, places.
///
/// 409 `stale` when `expected_updated_at` is not what it stands at; 409 `place_taken`; 422
/// `invalid_calendar`; 422 `native_without_calendar` when a place leaving it books natively; 503
/// `payments_unavailable` for a deposit without Stripe.
async fn set_calendar(State(panel): State<Panel>, caller: Caller, stripe: MaybeStripe, Ids(CalendarPath { id }): Ids<CalendarPath>, Body(b): Body<SetBody>) -> ApiResult<Json<CalendarDto>> {
	prepay_taken(&b.settings, &stripe)?;
	let new = NewCalendar {
		name: b.name,
		time_zone: b.time_zone,
		settings: b.settings,
		places: b.places,
	};
	let v = panel.set_calendar(&editor(&caller), id, new, b.expected_updated_at, Timestamp::now()).await?;
	Ok(Json(calendar_dto(v, &caller)))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "DeleteCalendar")]
struct DeleteBody {
	expected_updated_at: Timestamp,
}

#[derive(JsonSchema, Serialize)]
#[schemars(rename = "CalendarDeleted")]
struct DeletedDto {
	id: i64,
}

/// Deletes a calendar: gone from every read, its places free; its history stays.
///
/// 409 `stale`; 422 `native_without_calendar` while one of its places books natively.
async fn delete_calendar(State(panel): State<Panel>, caller: Caller, Ids(CalendarPath { id }): Ids<CalendarPath>, Body(b): Body<DeleteBody>) -> ApiResult<Json<DeletedDto>> {
	panel.delete_calendar(&editor(&caller), id, b.expected_updated_at, Timestamp::now()).await?;
	Ok(Json(DeletedDto { id }))
}

/// One change of a calendar.
#[derive(JsonSchema, Serialize)]
#[schemars(rename = "CalendarChange")]
struct ChangeDto {
	id: uuid::Uuid,
	at: Timestamp,
	/// create | set | delete: the calendar; member: one worker's standing in it.
	kind: String,
	worker_id: Option<i64>,
	by: String,
	before: Value,
	after: Value,
}

#[derive(JsonSchema, Serialize)]
#[schemars(rename = "CalendarHistory")]
struct HistoryDto {
	changes: Vec<ChangeDto>,
}

/// A calendar's changes, the latest first; a deleted calendar's too.
async fn calendar_history(State(panel): State<Panel>, Ids(CalendarPath { id }): Ids<CalendarPath>) -> ApiResult<Json<HistoryDto>> {
	let changes = panel
		.calendar_history(id)
		.await?
		.into_iter()
		.map(|c: StoredChange| ChangeDto {
			id: c.id,
			at: c.at,
			kind: c.kind,
			worker_id: c.worker,
			by: c.by,
			before: c.before,
			after: c.after,
		})
		.collect();
	Ok(Json(HistoryDto { changes }))
}

/// `{id}/workers/{worker}`.
#[derive(Deserialize, JsonSchema)]
struct MemberPath {
	id: i64,
	worker: i64,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "SetCalendarWorker")]
struct MemberBody {
	/// Their week, in the calendar's time zone, by the places' hours' rule.
	#[schemars(with = "Vec<OpeningHours>")]
	hours: Value,
	/// At most 100 spans, each ending after it starts.
	time_off: Vec<TimeOff>,
	active: bool,
	/// The `updated_at` read; null (or absent) for a worker not in the calendar yet.
	#[serde(default)]
	expected_updated_at: Option<Timestamp>,
}

/// A worker's week, time off and standing in a calendar, replaced whole (added when new).
///
/// 404 for a calendar or worker not there; 409 `stale`; 422 `invalid_calendar` naming each
/// refused field (`hours[0].opens`, `time_off[1].to`).
async fn set_member(State(panel): State<Panel>, caller: Caller, Ids(MemberPath { id, worker }): Ids<MemberPath>, Body(b): Body<MemberBody>) -> ApiResult<Json<CalendarDto>> {
	let new = NewMember {
		hours: b.hours,
		time_off: b.time_off,
		active: b.active,
	};
	let v = panel.set_member(&editor(&caller), id, worker, new, b.expected_updated_at, Timestamp::now()).await?;
	Ok(Json(calendar_dto(v, &caller)))
}

/// `from` to `to`, RFC 3339 instants, `to` excluded: at most 62 days.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct WindowQuery {
	from: Timestamp,
	to: Timestamp,
	gmb: Option<Gmbs>,
}

fn window(from: Timestamp, to: Timestamp) -> ApiResult<()> {
	if to <= from || to.duration_since(from) > MAX_WINDOW {
		return Err(Refusal::new(Code::BadRequest, "to must be after from, at most 62 days on"));
	}
	Ok(())
}

/// A lead with a slot, as a calendar shows it.
#[derive(JsonSchema, Serialize)]
#[schemars(rename = "Appointment")]
struct AppointmentDto {
	brand: String,
	lead_id: String,
	location: Option<String>,
	booking: LeadBookingDto,
	/// What the customer chose on the landing.
	flow: Option<LeadFlow>,
	quoted_cents: Option<i64>,
	estimate_inputs: Option<BTreeMap<InputId, InputId>>,
	/// The customer's name, phone, address and need, for a caller holding `sa:sites:work:pii:see`.
	#[serde(skip_serializing_if = "Option::is_none")]
	pii: Option<Value>,
	/// Who gave its worker the slot last; null while none did.
	assigned: Option<AssignedDto>,
	/// While its slot is held for a deposit: the link the customer pays by, the one the landing
	/// sends them to.
	pay_url: Option<String>,
}

/// Who gave a worker a slot.
#[derive(JsonSchema, Serialize)]
#[schemars(rename = "Assigned")]
struct AssignedDto {
	/// The operator's user id; null: the panel picked as the visitor booked (the fewest that day).
	by: Option<uuid::Uuid>,
	at: Timestamp,
}

/// Of a lead's PII, these keys only.
fn picked(pii: Option<Value>, keys: &[&str]) -> Option<Value> {
	let Value::Object(m) = pii? else { return None };
	Some(Value::Object(m.into_iter().filter(|(k, _)| keys.contains(&k.as_str())).collect::<Map<_, _>>()))
}

impl From<Appointment> for AppointmentDto {
	fn from(a: Appointment) -> Self {
		let r = a.lead;
		Self {
			brand: r.brand_id,
			lead_id: r.lead_id,
			location: r.location_id,
			booking: r.booking.into(),
			flow: r.flow,
			quoted_cents: r.quoted_cents,
			estimate_inputs: r.estimate_inputs,
			pii: picked(a.pii, &["name", "phone", "address", "need"]),
			assigned: a.assigned.map(|x| AssignedDto { by: x.by, at: x.at }),
			pay_url: None,
		}
	}
}

#[derive(JsonSchema, Serialize)]
#[schemars(rename = "Appointments")]
struct AppointmentsDto {
	appointments: Vec<AppointmentDto>,
}

/// Every lead of the calendar's places with a slot starting in `[from, to)`, any provider, the
/// earliest first, with its worker; `gmb` narrows to the places linked to those GMBs.
async fn appointments(
	State(panel): State<Panel>,
	caller: Caller,
	stripe: MaybeStripe,
	Ids(CalendarPath { id }): Ids<CalendarPath>,
	Params(q): Params<WindowQuery>,
) -> ApiResult<Json<AppointmentsDto>> {
	window(q.from, q.to)?;
	let now = Timestamp::now();
	let rows = panel.appointments(id, q.from, q.to, q.gmb.as_ref().map(|g| g.0.as_slice()), pii(&caller)).await?;
	let mut appointments = Vec::with_capacity(rows.len());
	for a in rows {
		let b = &a.lead.booking;
		let pay_url = match &stripe {
			Some(Extension(s)) if b.status == BookingStatus::Held && b.hold_until.is_some_and(|h| h > now) => Some(s.pay_url(
				&panel,
				&BrandId::parse(&a.lead.brand_id).wrap_err("a stored brand")?,
				&LeadId::parse(&a.lead.lead_id).wrap_err("a stored lead")?,
			)),
			_ => None,
		};
		appointments.push(AppointmentDto { pay_url, ..a.into() });
	}
	Ok(Json(AppointmentsDto { appointments }))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SlotsQuery {
	/// The first local day.
	from: jiff::civil::Date,
	/// 1–31.
	days: u32,
}

/// A calendar's free starts, each with who is free at it.
#[derive(JsonSchema, Serialize)]
#[schemars(rename = "CalendarSlots")]
struct SlotsDto {
	/// IANA: what `date` and `time` are local to.
	time_zone: String,
	days: Vec<FreeDayDto>,
}

/// A local day's free starts, in order; none on a day past the horizon, before today, or all taken.
#[derive(JsonSchema, Serialize)]
#[schemars(rename = "FreeDay")]
struct FreeDayDto {
	date: jiff::civil::Date,
	starts: Vec<FreeStartDto>,
}

#[derive(JsonSchema, Serialize)]
#[schemars(rename = "FreeStart")]
struct FreeStartDto {
	/// `HH:MM`, local.
	time: String,
	start_at: Timestamp,
	/// The active workers free then: within their hours, off no time off, clear of every
	/// appointment (in any calendar) and its buffer.
	worker_ids: Vec<i64>,
}

/// The calendar's free starts over `days` local days from `from`: the starts its landings offer
/// (no sooner than the notice, none past the horizon), each with the workers free at it.
///
/// 400 for `days` out of 1–31.
async fn free_starts(State(panel): State<Panel>, Ids(CalendarPath { id }): Ids<CalendarPath>, Params(q): Params<SlotsQuery>) -> ApiResult<Json<SlotsDto>> {
	if !(1..=LIMITS.max_slot_days).contains(&q.days) {
		return Err(Refusal::new(Code::BadRequest, "days is 1 to 31"));
	}
	let (time_zone, days) = panel.free_starts(id, q.from, q.days, Timestamp::now()).await?;
	let days = days
		.into_iter()
		.map(|d| FreeDayDto {
			date: d.date,
			starts: d
				.starts
				.into_iter()
				.map(|s| FreeStartDto {
					time: s.time,
					start_at: s.at,
					worker_ids: s.workers,
				})
				.collect(),
		})
		.collect();
	Ok(Json(SlotsDto { time_zone, days }))
}

/// `{id}/appointments/{brand}/{lead}`.
#[derive(Deserialize, JsonSchema)]
struct AppointmentPath {
	id: i64,
	brand: BrandId,
	lead: LeadId,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct FreeQuery {
	/// Where the slot would move; absent: where it is.
	start_at: Option<Timestamp>,
}

/// Who could take the slot instead.
#[derive(JsonSchema, Serialize)]
#[schemars(rename = "FreeWorkers")]
struct FreeDto {
	start_at: Timestamp,
	end_at: Timestamp,
	workers: Vec<FreeWorkerDto>,
}

#[derive(JsonSchema, Serialize)]
#[schemars(rename = "FreeWorker")]
struct FreeWorkerDto {
	worker_id: i64,
	name: String,
	/// Within their hours, clear of time off and buffers; false: an operator's call past them.
	fits: bool,
}

/// The calendar's workers with no other appointment over a lead's slot (at `start_at`, else where
/// it is), but the one who has it: whom it may be given to.
///
/// 404 for a lead not of the calendar's places.
async fn free_workers(State(panel): State<Panel>, Ids(AppointmentPath { id, brand, lead }): Ids<AppointmentPath>, Params(q): Params<FreeQuery>) -> ApiResult<Json<FreeDto>> {
	let free = panel.free_workers(id, &brand, &lead, q.start_at, Timestamp::now()).await?;
	Ok(Json(FreeDto {
		start_at: free.start,
		end_at: free.end,
		workers: free
			.workers
			.into_iter()
			.map(|w| FreeWorkerDto {
				worker_id: w.worker,
				name: w.name,
				fits: w.fits,
			})
			.collect(),
	}))
}

/// A subcontracted worker.
#[derive(JsonSchema, Serialize)]
#[schemars(rename = "Worker")]
struct WorkerDto {
	id: i64,
	name: String,
	/// Lowercase: the first user to sign in with it verified is them.
	email: String,
	phone: Option<String>,
	/// Whether they signed in yet.
	signed_in: bool,
	/// What a change must name as `expected_updated_at`.
	updated_at: Timestamp,
}

impl From<StoredWorker> for WorkerDto {
	fn from(w: StoredWorker) -> Self {
		Self {
			id: w.id,
			name: w.name,
			email: w.email,
			phone: w.phone,
			signed_in: w.bound,
			updated_at: w.updated_at,
		}
	}
}

#[derive(JsonSchema, Serialize)]
#[schemars(rename = "Workers")]
struct WorkersDto {
	workers: Vec<WorkerDto>,
}

/// Every worker, by name.
async fn list_workers(State(panel): State<Panel>) -> ApiResult<Json<WorkersDto>> {
	Ok(Json(WorkersDto {
		workers: panel.workers().await?.into_iter().map(Into::into).collect(),
	}))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "NewWorker")]
struct WorkerBody {
	name: String,
	email: String,
	/// E.164.
	#[serde(default)]
	phone: Option<String>,
}

/// A new worker: whoever signs in first with that email verified is them.
///
/// 409 `email_taken`; 422 `invalid_calendar` naming each refused field.
async fn add_worker(State(panel): State<Panel>, Body(b): Body<WorkerBody>) -> ApiResult<Created<WorkerDto>> {
	let w = panel
		.add_worker(
			NewWorker {
				name: b.name,
				email: b.email,
				phone: b.phone,
			},
			Timestamp::now(),
		)
		.await?;
	Ok(Created(w.into()))
}

/// A worker.
async fn get_worker(State(panel): State<Panel>, Ids(CalendarPath { id }): Ids<CalendarPath>) -> ApiResult<Json<WorkerDto>> {
	let w = panel.worker(id).await?.ok_or(Refusal::new(Code::NotFound, "not found"))?;
	Ok(Json(w.into()))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "SetWorker")]
struct SetWorkerBody {
	name: String,
	/// Another email than theirs unbinds them, for whoever signs in with it.
	email: String,
	#[serde(default)]
	phone: Option<String>,
	expected_updated_at: Timestamp,
}

/// A worker's name and contact, replaced whole.
///
/// 409 `stale`, `email_taken`; 422 `invalid_calendar`.
async fn set_worker(State(panel): State<Panel>, Ids(CalendarPath { id }): Ids<CalendarPath>, Body(b): Body<SetWorkerBody>) -> ApiResult<Json<WorkerDto>> {
	let new = NewWorker {
		name: b.name,
		email: b.email,
		phone: b.phone,
	};
	Ok(Json(panel.set_worker(id, new, b.expected_updated_at, Timestamp::now()).await?.into()))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "BookingAssign")]
struct AssignBody {
	worker_id: i64,
	/// Where the slot moves; absent: it stays where it is.
	#[serde(default)]
	start_at: Option<Timestamp>,
}

/// Gives a lead's slot to a worker of its place's calendar, or moves it (`booking.assigned`):
/// past the worker's hours and buffers if the operator says so, never over another of their
/// appointments.
///
/// 409 `no_calendar` for a place in none; 409 `worker_unavailable` for a worker not active
/// there; 409 `worker_busy` for one with another appointment then; 409 `not_booked` / `booking_done` where the booking stands; 400 for a
/// provider's slot moved here.
async fn assign(
	State(panel): State<Panel>,
	caller: Caller,
	Ids(LeadPath { brand, lead }): Ids<LeadPath>,
	IdempotencyKey(key): IdempotencyKey,
	Body(b): Body<AssignBody>,
) -> ApiResult<Upserted<Journaled>> {
	let done = panel.assign_once(caller.by, &brand, &lead, b.worker_id, b.start_at, Timestamp::now(), key.as_deref()).await?;
	Ok(recorded(done, |e| Journaled { event_id: e.raw() }))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct JobsQuery {
	from: Timestamp,
	to: Timestamp,
}

/// A slot given to the caller.
#[derive(JsonSchema, Serialize)]
#[schemars(rename = "Job")]
struct JobDto {
	brand: String,
	lead_id: String,
	location: Option<String>,
	booking: LeadBookingDto,
	flow: Option<LeadFlow>,
	quoted_cents: Option<i64>,
	estimate_inputs: Option<BTreeMap<InputId, InputId>>,
	/// The customer's name, phone, address, need and locality, as they left them.
	customer: Option<Value>,
	/// IANA: the clock of its place's calendar; null: its place left every calendar since.
	time_zone: Option<String>,
}

impl From<(Appointment, Option<String>)> for JobDto {
	fn from((a, time_zone): (Appointment, Option<String>)) -> Self {
		let r = a.lead;
		Self {
			brand: r.brand_id,
			lead_id: r.lead_id,
			location: r.location_id,
			booking: r.booking.into(),
			flow: r.flow,
			quoted_cents: r.quoted_cents,
			estimate_inputs: r.estimate_inputs,
			customer: picked(a.pii, &["name", "phone", "address", "need", "locality"]),
			time_zone,
		}
	}
}

#[derive(JsonSchema, Serialize)]
#[schemars(rename = "Jobs")]
struct JobsDto {
	/// Who the caller is; null: no worker has their verified email.
	worker: Option<JobsWorkerDto>,
	jobs: Vec<JobDto>,
}

#[derive(JsonSchema, Serialize)]
#[schemars(rename = "JobsWorker")]
struct JobsWorkerDto {
	id: i64,
	name: String,
}

/// Who the caller is, and their own slots starting in `[from, to)` with their customers' contact:
/// the appointments given to the worker their verified email makes them.
async fn jobs(State(panel): State<Panel>, caller: Caller, Params(q): Params<JobsQuery>) -> ApiResult<Json<JobsDto>> {
	window(q.from, q.to)?;
	panel.bind_worker(caller.user_id, &caller.email, caller.email_verified).await?;
	let j = panel.jobs(caller.user_id, q.from, q.to).await?;
	Ok(Json(JobsDto {
		worker: j.worker.map(|w| JobsWorkerDto { id: w.id, name: w.name }),
		jobs: j.jobs.into_iter().map(Into::into).collect(),
	}))
}

/// How a worker closes a slot.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(rename = "JobClosed")]
enum JobClosed {
	Done,
	NoShow,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "JobStatus")]
struct JobStatusBody {
	status: JobClosed,
}

/// The caller closes a slot given to them: done or no show.
///
/// 404 for a lead not theirs; 409 `not_booked` unless it is booked.
async fn close_job(State(panel): State<Panel>, caller: Caller, Ids(LeadPath { brand, lead }): Ids<LeadPath>, Body(b): Body<JobStatusBody>) -> ApiResult<Json<Journaled>> {
	panel.bind_worker(caller.user_id, &caller.email, caller.email_verified).await?;
	let closed = match b.status {
		JobClosed::Done => Closed::Done,
		JobClosed::NoShow => Closed::NoShow,
	};
	let id = panel.close_job(caller.by, caller.user_id, &brand, &lead, closed, Timestamp::now()).await?;
	Ok(Json(Journaled { event_id: id.raw() }))
}

/// What a landing gets: `{}` for a place in no calendar and for a brand or slug that cannot
/// name one, never the 404 that would take a page down.
pub(crate) async fn live(State(panel): State<Panel>, Path((brand, slug)): Path<(String, String)>, Query(q): Query<HashMap<String, String>>) -> Response {
	let bad = |why: &str| (StatusCode::BAD_REQUEST, Json(json!({ "error": why }))).into_response();
	let Some(from) = q.get("from").and_then(|d| panel_core::fact::day("from", d).ok()) else {
		return bad("from is a date like 2026-12-08");
	};
	let Some(days) = q.get("days").and_then(|d| d.parse::<u32>().ok()).filter(|d| (1..=LIMITS.max_slot_days).contains(d)) else {
		return bad("days is 1 to 31");
	};
	if q.keys().any(|k| k != "from" && k != "days") {
		return bad("only from and days");
	}
	let (Ok(brand), Ok(slug)) = (BrandId::parse(&brand), LocationId::parse(&slug)) else {
		return Json(json!({})).into_response();
	};
	match panel.slots(&brand, &slug, from, days, Timestamp::now()).await {
		Ok(LiveSlots::Slots(s)) => Json(s).into_response(),
		Ok(LiveSlots::None) => Json(json!({})).into_response(),
		Ok(LiveSlots::Withdrawn) => (StatusCode::NOT_FOUND, Json(json!({ "error": "not_found" }))).into_response(),
		Err(e) => {
			crate::report(&e, "serving a place's slots to a site");
			(StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": "internal error" }))).into_response()
		}
	}
}
