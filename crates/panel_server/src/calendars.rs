//! The calendars over HTTP (`panel::calendar`): the operators' calendars, workers and
//! appointments under `/api/v1`, a slot given or moved, a worker's own jobs (`sa:sites:jobs:own`),
//! and the landings' free starts under `/api/internal`, which has no assertion.
//!
//! ```text
//! GET /api/internal/brands/{brand}/locations/{slug}/slots?from=YYYY-MM-DD&days=1..31[&postal_code=63000]
//!     Slots (`covered` too when a postal code was asked); {} for a place in no calendar or
//!     unknown; 404 only when withdrawn; 400 for a query that is not one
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
use jiff::{SignedDuration, Timestamp, civil::Date};
use panel::{
	Panel,
	calendar::{Appointment, CalendarError, CalendarView, LiveSlots, NewCalendar, NewMember, NewWorker},
	job::Job,
	routing::{Rates, Shares},
	store::{
		calendars::{StoredChange, StoredWorker},
		routing::Given,
	},
};
use panel_core::{
	booking::{BookingStatus, Closed, PhotoRole, Rejection},
	calendar::{LIMITS, Settings, TimeOff},
	fact::{CustomerLocale, LeadFlow, PaymentMethod},
	ids::{LeadId, LocationId},
	place::{FieldErrors, OpeningHours},
	pricing::InputId,
	routing::{Changed, Coverage, Mode, Out, PostalCode, Routing, Scored, Setting, Why},
};
use sa_auth::{Gate, Jobs, Leads, Places, Work};
use sa_wire::ids::BrandId;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use uuid::Uuid;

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
		ApiRoute::new(M::PUT, "/calendars/{id}/workers/{worker}/commission", edit, set_commission),
		ApiRoute::new(M::GET, "/calendars/{id}/slots", work, free_starts),
		ApiRoute::new(M::GET, "/calendars/{id}/routing", work, standing),
		ApiRoute::new(M::GET, "/calendars/{id}/routing/preview", work, preview),
		ApiRoute::new(M::GET, "/calendars/{id}/routing/workers/{worker}", work, worker_picks),
		ApiRoute::new(M::GET, "/calendars/{id}/appointments", work, appointments),
		ApiRoute::new(M::GET, "/calendars/{id}/appointments/{brand}/{lead}/free", work, free_workers),
		ApiRoute::new(M::GET, "/coverage", work, coverage),
		ApiRoute::new(M::GET, "/workers", work, list_workers),
		ApiRoute::new(M::POST, "/workers", edit, add_worker),
		ApiRoute::new(M::GET, "/workers/{id}", work, get_worker),
		ApiRoute::new(M::PUT, "/workers/{id}", edit, set_worker),
		ApiRoute::new(M::POST, "/leads/{brand}/{lead}/booking/assign", Gate::USER.needs(Leads::Edit), assign),
		ApiRoute::new(M::GET, "/jobs", own, jobs),
		ApiRoute::new(M::GET, "/jobs/me", own, jobs_me),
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
			CalendarError::RoutingCurrencyInUse => Refusal::new(Self::RoutingCurrencyInUse, e.to_string()),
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
	/// The areas they serve in this calendar: `"all"` (a lead that said none too), or postal codes.
	coverage: Coverage,
	/// The operator's priority: 10 000 is 1×, 0 reached by the random share alone.
	priority_bp: u32,
	/// Our share of what they collect, in basis points (2 500 is 25 %); null: not agreed, and
	/// their payments are refused.
	commission_bp: Option<u32>,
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
				coverage: m.member.coverage,
				priority_bp: m.member.priority_bp,
				commission_bp: m.member.commission_bp,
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
struct GmbQuery {
	gmb: Option<Gmbs>,
}

/// 404 for a calendar holding no place linked to one of `gmb`.
async fn selected(panel: &Panel, id: i64, gmb: Option<&Gmbs>) -> ApiResult<()> {
	match gmb {
		Some(g) if !panel.calendars(Some(&g.0)).await?.iter().any(|c| c.calendar.id == id) => Err(Refusal::new(Code::NotFound, "not found")),
		_ => Ok(()),
	}
}

/// The calendars; with `gmb`, those holding a place linked to one of them.
async fn list_calendars(State(panel): State<Panel>, caller: Caller, Params(q): Params<GmbQuery>) -> ApiResult<Json<CalendarsDto>> {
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
/// 409 `stale` when `expected_updated_at` is not what it stands at; 409 `place_taken`; 409
/// `routing_currency_in_use` when the routing currency changes under picks in the window; 422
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
	/// `"all"`, or at most 500 postal codes, each once.
	coverage: Coverage,
	/// 0–100 000; 10 000 is 1×.
	priority_bp: u32,
	/// The `updated_at` read; null (or absent) for a worker not in the calendar yet.
	#[serde(default)]
	expected_updated_at: Option<Timestamp>,
}

/// A worker's week, time off, coverage, priority and standing in a calendar, replaced whole (added
/// when new).
///
/// 404 for a calendar or worker not there; 409 `stale`; 422 `invalid_calendar` naming each
/// refused field (`hours[0].opens`, `time_off[1].to`, `coverage[2]`, `priority_bp`), and a 65th
/// worker (`worker`).
async fn set_member(State(panel): State<Panel>, caller: Caller, Ids(MemberPath { id, worker }): Ids<MemberPath>, Body(b): Body<MemberBody>) -> ApiResult<Json<CalendarDto>> {
	let new = NewMember {
		hours: b.hours,
		time_off: b.time_off,
		active: b.active,
		coverage: b.coverage,
		priority_bp: b.priority_bp,
	};
	let v = panel.set_member(&editor(&caller), id, worker, new, b.expected_updated_at, Timestamp::now()).await?;
	Ok(Json(calendar_dto(v, &caller)))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "Commission")]
struct CommissionBody {
	/// 0–10 000; null: not agreed.
	commission_bp: Option<u32>,
	/// The worker's `updated_at` read.
	expected_updated_at: Timestamp,
}

/// Our share of what a worker of the calendar collects.
///
/// 404 for a calendar, or a worker not in it; 409 `stale`; 422 `invalid_calendar` (`commission_bp`).
async fn set_commission(State(panel): State<Panel>, caller: Caller, Ids(MemberPath { id, worker }): Ids<MemberPath>, Body(b): Body<CommissionBody>) -> ApiResult<Json<CalendarDto>> {
	let v = panel
		.set_commission(&editor(&caller), id, worker, b.commission_bp, b.expected_updated_at, Timestamp::now())
		.await?;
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
	/// Where the job is.
	postal_code: Option<PostalCode>,
	/// When its job's payment was recorded; null while none was.
	paid_at: Option<Timestamp>,
	/// The customer's name, phone, address and need, for a caller holding `sa:sites:work:pii:see`.
	#[serde(skip_serializing_if = "Option::is_none")]
	pii: Option<Value>,
	/// Who gave its worker the slot last; null while none did.
	assigned: Option<AssignedDto>,
	/// The panel's latest pick for it, as journaled: whom it ranked, the draw, who it left out.
	pick: Option<PickDto>,
	/// While its slot is held for a deposit: the link the customer pays by, the one the landing
	/// sends them to.
	pay_url: Option<String>,
}

/// Who gave a worker a slot.
#[derive(JsonSchema, Serialize)]
#[schemars(rename = "Assigned")]
struct AssignedDto {
	/// The operator's user id; null: the panel picked as the visitor booked (its `pick` says why).
	by: Option<uuid::Uuid>,
	/// The operator's name as the panel last saw them (their email when seen only acting in
	/// another's account); null for the panel, or one not seen since it keeps names.
	by_name: Option<String>,
	at: Timestamp,
}

/// The panel's pick of a lead's worker: its journaled why, whom it chose, and the calendar's
/// settings then.
#[derive(JsonSchema, Serialize)]
#[schemars(rename = "RoutingPicked")]
struct PickDto {
	picked_at: Timestamp,
	worker_id: i64,
	/// The settings' revision then (1: as created), and their window.
	revision: u32,
	window_days: u32,
	#[serde(flatten)]
	why: Why,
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
			postal_code: r.postal_code,
			paid_at: r.paid_at,
			pii: picked(a.pii, &["name", "phone", "address", "need"]),
			assigned: a.assigned.map(|x| AssignedDto {
				by: x.by,
				by_name: x.by_name,
				at: x.at,
			}),
			pick: a.pick.map(|p| PickDto {
				picked_at: p.at,
				worker_id: p.worker,
				revision: p.revision,
				window_days: p.window_days,
				why: p.why,
			}),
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
	/// The lead's area: only the workers covering it. Absent: a lead that said none, which only
	/// the workers covering `all` take.
	postal_code: Option<PostalCode>,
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

/// The calendar's free starts over `days` local days from `from` for a lead in `postal_code`: the
/// starts its landings offer (no sooner than the notice, none past the horizon), each with the
/// covering workers free at it.
///
/// 400 for `days` out of 1–31.
async fn free_starts(State(panel): State<Panel>, Ids(CalendarPath { id }): Ids<CalendarPath>, Params(q): Params<SlotsQuery>) -> ApiResult<Json<SlotsDto>> {
	if !(1..=LIMITS.max_slot_days).contains(&q.days) {
		return Err(Refusal::new(Code::BadRequest, "days is 1 to 31"));
	}
	let (time_zone, days) = panel.free_starts(id, q.from, q.days, q.postal_code.as_ref(), Timestamp::now()).await?;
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

/// How a calendar's workers stand for routing.
#[derive(JsonSchema, Serialize)]
#[schemars(rename = "RoutingStanding")]
struct StandingDto {
	calendar_id: i64,
	routing: Routing,
	/// The settings' revision (1: as created), who saved it and when.
	revision: u32,
	revised_by: String,
	revised_at: Timestamp,
	/// The assignments counted are those whose slot started in `[counted_from, counted_to)`; the
	/// picks counted, those made from `counted_from` on.
	counted_from: Timestamp,
	counted_to: Timestamp,
	/// The calendar's record: what a worker's own is weighed against.
	assignments: i64,
	value: i64,
	/// Its mean commission per assignment, in thousandths of a minor unit: the prior every ev is
	/// pulled toward; null: none counted.
	mean_millicents: Option<i64>,
	/// Over every counted assignment, against each worker's own.
	rates: RatesDto,
	/// Done without a payment, per worker with a counted assignment, in thousandths.
	done_unpaid_per_worker_milli: Option<u32>,
	/// The panel's picks counted.
	picks: u32,
	/// The changes within the window that moved the shares, oldest first.
	markers: Vec<MarkerDto>,
	/// The random share by local month, oldest first, every month of the window.
	exploration: Vec<ExploredMonthDto>,
	/// In the order a pick would rank them with everyone free.
	workers: Vec<WorkerStandingDto>,
}

/// Rates over counted assignments; null where nothing is counted to divide by.
#[derive(JsonSchema, Serialize)]
#[schemars(rename = "RoutingRates")]
struct RatesDto {
	/// Of the assignments, in millionths: the no-shows, and those with a payment.
	no_show_ppm: Option<u32>,
	paid_ppm: Option<u32>,
	/// What a paid one billed on average, in minor units of `routing.currency`.
	billed_per_paid: Option<i64>,
}

impl From<Rates> for RatesDto {
	fn from(r: Rates) -> Self {
		Self {
			no_show_ppm: r.no_show_ppm,
			paid_ppm: r.paid_ppm,
			billed_per_paid: r.billed_per_paid,
		}
	}
}

#[derive(JsonSchema, Serialize)]
#[schemars(rename = "RoutingMarker")]
struct MarkerDto {
	at: Timestamp,
	/// Whoever made it, by the name the panel last saw them under.
	by: String,
	/// Null: the calendar's settings.
	worker_id: Option<i64>,
	changed: Changed,
	/// What it moved, before and after: the routing settings (null before routing was brought
	/// in), `active`, the coverage or the priority; both null for a worker joining.
	from: Option<Setting>,
	to: Option<Setting>,
}

#[derive(JsonSchema, Serialize)]
#[schemars(rename = "RoutingExploredMonth")]
struct ExploredMonthDto {
	/// Its first day.
	month: jiff::civil::Date,
	picks: u32,
	/// The random picks each worker got.
	explored: Vec<WorkerCount>,
	/// What the random picks gave up against always taking the first: Σ(first's ev − chosen's ev),
	/// in thousandths of a minor unit; per request, divided by `picks`.
	given_up_millicents: i64,
	given_up_per_pick_millicents: i64,
}

#[derive(JsonSchema, Serialize)]
struct WorkerCount {
	worker_id: i64,
	n: u32,
}

/// What a worker received of the picks against what the picks implied.
#[derive(JsonSchema, Serialize)]
#[schemars(rename = "RoutingShares")]
struct SharesDto {
	/// The picks that chose them, and of those, the ones drawn at random.
	received: u32,
	explored: u32,
	/// Σp over the picks they were a candidate of, in millionths: how many they were to receive.
	implied_ppm: u64,
	/// Σp(1−p), in millionths: the variance around implied; its square root is the band's half width.
	variance_ppm: u64,
}

impl From<Shares> for SharesDto {
	fn from(s: Shares) -> Self {
		Self {
			received: s.received,
			explored: s.explored,
			implied_ppm: s.implied_ppm,
			variance_ppm: s.variance_ppm,
		}
	}
}

#[derive(JsonSchema, Serialize)]
#[schemars(rename = "RoutingWeek")]
struct WeekDto {
	/// Its local Monday.
	week: jiff::civil::Date,
	#[serde(flatten)]
	shares: SharesDto,
}

#[derive(JsonSchema, Serialize)]
#[schemars(rename = "WorkerStanding")]
struct WorkerStandingDto {
	worker_id: i64,
	name: String,
	active: bool,
	coverage: Coverage,
	priority_bp: u32,
	/// Among the active, 1 the first; null: inactive.
	rank: Option<usize>,
	/// Counted assignments, and the commission they brought (minor units of `routing.currency`).
	assignments: i64,
	value: i64,
	/// Expected commission of their next assignment, in thousandths of a minor unit, and it times
	/// their priority.
	ev_millicents: i64,
	score_millicents: i64,
	/// The ev's split: their own record's mean commission (null: none counted), and its weight in
	/// millionths against the calendar's mean (`mean_millicents`), which carries the rest.
	measured_millicents: Option<i64>,
	own_ppm: u32,
	/// Of the counted: closed done, no-show, still booked, with a payment, done without one.
	done: u32,
	no_show: u32,
	open: u32,
	paid: u32,
	done_unpaid: u32,
	/// What the counted ones' payments billed (minor units of `routing.currency`).
	billed: i64,
	rates: RatesDto,
	/// Of the counted, those the random share gave them, and their commission.
	explored_assignments: i64,
	explored_value: i64,
	/// Over the window's picks.
	shares: SharesDto,
	/// By local week, oldest first, every week of the window.
	weeks: Vec<WeekDto>,
	/// Slots operators gave them.
	operator_assigns: u32,
}

/// Each worker of a calendar as routing sees them now: their record, ev and score, their rank,
/// the share they received against what the picks implied (overall and by week, with the changes
/// that moved it), and what the random share cost by month.
///
/// 500 when a counted lead has a payment in another currency than the calendar routes by.
async fn standing(State(panel): State<Panel>, Ids(CalendarPath { id }): Ids<CalendarPath>, Params(q): Params<GmbQuery>) -> ApiResult<Json<StandingDto>> {
	selected(&panel, id, q.gmb.as_ref()).await?;
	let s = panel.standing(id, Timestamp::now()).await?;
	Ok(Json(StandingDto {
		calendar_id: s.calendar.id,
		routing: s.calendar.settings.routing,
		revision: s.revision.n,
		revised_by: s.revision.by,
		revised_at: s.revision.at,
		counted_from: s.counted_from,
		counted_to: s.counted_to,
		assignments: s.total.assignments,
		value: s.total.value,
		mean_millicents: s.mean_millicents,
		rates: s.rates.into(),
		done_unpaid_per_worker_milli: s.done_unpaid_per_worker_milli,
		picks: s.picks,
		markers: s
			.markers
			.into_iter()
			.map(|m| MarkerDto {
				at: m.at,
				by: m.by,
				worker_id: m.worker,
				changed: m.changed,
				from: m.from,
				to: m.to,
			})
			.collect(),
		exploration: s
			.exploration
			.into_iter()
			.map(|m| ExploredMonthDto {
				month: m.month,
				picks: m.picks,
				explored: m.explored.into_iter().map(|(worker_id, n)| WorkerCount { worker_id, n }).collect(),
				given_up_millicents: m.given_up_millicents,
				given_up_per_pick_millicents: if m.picks == 0 { 0 } else { m.given_up_millicents / i64::from(m.picks) },
			})
			.collect(),
		workers: s
			.workers
			.into_iter()
			.map(|w| WorkerStandingDto {
				worker_id: w.member.worker,
				name: w.name,
				active: w.member.active,
				coverage: w.member.coverage,
				priority_bp: w.member.priority_bp,
				rank: w.rank,
				assignments: w.scored.assignments,
				value: w.scored.value,
				ev_millicents: w.scored.ev_millicents,
				score_millicents: w.scored.score_millicents,
				measured_millicents: w.measured_millicents,
				own_ppm: w.own_ppm,
				done: w.done,
				no_show: w.no_show,
				open: w.open,
				paid: w.paid,
				done_unpaid: w.done_unpaid,
				billed: w.billed,
				rates: w.rates.into(),
				explored_assignments: w.explored.assignments,
				explored_value: w.explored.value,
				shares: w.shares.into(),
				weeks: w.weeks.into_iter().map(|(week, s)| WeekDto { week, shares: s.into() }).collect(),
				operator_assigns: w.operator_assigns,
			})
			.collect(),
	}))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PreviewQuery {
	start_at: Timestamp,
	/// The lead's area; absent: a lead that said none.
	postal_code: Option<PostalCode>,
	/// A what-if: this worker at `priority_bp` — both or neither.
	worker_id: Option<i64>,
	priority_bp: Option<u32>,
	gmb: Option<Gmbs>,
}

/// Who the next request at a start, from an area, would go to.
#[derive(JsonSchema, Serialize)]
#[schemars(rename = "RoutingPreview")]
struct PreviewDto {
	start_at: Timestamp,
	end_at: Timestamp,
	postal_code: Option<PostalCode>,
	/// Why the request would be refused; null: it would be given.
	refused: Option<Rejection>,
	explore_bp: u32,
	/// The calendar's record the evs are weighed against.
	assignments: i64,
	value: i64,
	/// Ranked, each with the chance the pick would give them: the first is the pick outside the
	/// random share.
	candidates: Vec<Scored>,
	excluded: Vec<Out>,
	/// Asked a what-if: this request's candidates under it, and each worker's implied share of the
	/// window's picks as they were and as they would have been.
	what_if: Option<WhatIfDto>,
}

#[derive(JsonSchema, Serialize)]
#[schemars(rename = "RoutingWhatIf")]
struct WhatIfDto {
	worker_id: i64,
	priority_bp: u32,
	candidates: Vec<Scored>,
	implied: Vec<ImpliedDto>,
}

#[derive(JsonSchema, Serialize)]
struct ImpliedDto {
	worker_id: i64,
	/// In millionths of a pick.
	implied_ppm: u64,
	what_if_ppm: u64,
}

/// Who a request from `postal_code` at `start_at` would go to now, and each eligible worker's
/// chance; who could not take it, and why. With `worker_id` and `priority_bp`: how that priority
/// would rank this request, and move the shares the window's picks implied.
///
/// 422 `invalid_calendar` for one of `worker_id`, `priority_bp` without the other, a priority out
/// of range or a worker not of the calendar.
async fn preview(State(panel): State<Panel>, Ids(CalendarPath { id }): Ids<CalendarPath>, Params(q): Params<PreviewQuery>) -> ApiResult<Json<PreviewDto>> {
	selected(&panel, id, q.gmb.as_ref()).await?;
	let what_if = match (q.worker_id, q.priority_bp) {
		(Some(w), Some(bp)) => Some((w, bp)),
		(None, None) => None,
		_ => return Err(CalendarError::Invalid(FieldErrors::from([("worker_id".to_owned(), "and priority_bp come together".to_owned())])).into()),
	};
	let p = panel.preview(id, q.start_at, q.postal_code, what_if, Timestamp::now()).await?;
	let routing = panel.calendar(id).await?.ok_or(Refusal::new(Code::NotFound, "not found"))?.calendar.settings.routing;
	Ok(Json(PreviewDto {
		start_at: p.start,
		end_at: p.end,
		postal_code: p.area,
		refused: p.refused,
		explore_bp: routing.explore_bp,
		assignments: p.eligible.total.assignments,
		value: p.eligible.total.value,
		candidates: p.eligible.ranking.map(|r| r.scored).unwrap_or_default(),
		excluded: p.eligible.excluded,
		what_if: p.what_if.map(|w| WhatIfDto {
			worker_id: w.worker,
			priority_bp: w.priority_bp,
			candidates: w.candidates,
			implied: w
				.implied_ppm
				.into_iter()
				.map(|(worker_id, (implied_ppm, what_if_ppm))| ImpliedDto {
					worker_id,
					implied_ppm,
					what_if_ppm,
				})
				.collect(),
		}),
	}))
}

#[derive(Deserialize, JsonSchema)]
struct WorkerPath {
	id: i64,
	worker: i64,
}

/// A worker's picks in a calendar and their ev over the window.
#[derive(JsonSchema, Serialize)]
#[schemars(rename = "WorkerPicks")]
struct WorkerPicksDto {
	/// When they joined the calendar.
	joined_at: Timestamp,
	/// Every calendar of theirs (with `gmb`, those holding a selected place), this one included,
	/// as the calendars are listed.
	memberships: Vec<MembershipDto>,
	/// Newest first: the panel's picks, and the slots moved to them otherwise.
	picks: Vec<PickOutcomeDto>,
	/// Oldest first: at each pick they were a candidate of, their ev and score then.
	series: Vec<EvPointDto>,
}

#[derive(JsonSchema, Serialize)]
#[schemars(rename = "WorkerMembership")]
struct MembershipDto {
	calendar_id: i64,
	name: String,
	/// Among its active workers, 1 the first; null: inactive there.
	rank: Option<usize>,
	/// Its active workers.
	routed: usize,
}

/// How they were given a slot.
#[derive(JsonSchema, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[schemars(rename = "WorkerGiven")]
enum GivenDto {
	/// The panel's pick: its mode, their chance, how many could take it.
	Pick { mode: Mode, p_ppm: u32, candidates: u32 },
	/// An operator moved it to them; `by_name` null: one the panel has seen no name of.
	Operator { by_name: Option<String> },
	/// Journaled before routing said why.
	None,
}

#[derive(JsonSchema, Serialize)]
struct PickOutcomeDto {
	brand_id: String,
	lead_id: String,
	given_at: Timestamp,
	given: GivenDto,
	/// The lead's postal code; null: it said none.
	postal_code: Option<PostalCode>,
	/// The lead's slot now; null once canceled without one.
	start_at: Option<Timestamp>,
	status: BookingStatus,
	/// False: an operator gave the slot to another since.
	still_theirs: bool,
	/// What its payments brought and billed, in minor units of the calendar's routing currency;
	/// whether any was recorded.
	commission: i64,
	billed: i64,
	paid: bool,
	/// When its outcome counts toward their record: the slot's start plus the maturity.
	matures_at: Option<Timestamp>,
}

#[derive(JsonSchema, Serialize)]
struct EvPointDto {
	at: Timestamp,
	ev_millicents: i64,
	score_millicents: i64,
	/// Their own record's mean commission then; null: none counted.
	measured_millicents: Option<i64>,
}

/// The slots of the window given to a worker (the panel's picks, an operator's moves to them, those
/// from before routing), each with what became of its lead and when it counts; and their ev and
/// score at each pick they were a candidate of.
///
/// 404 for a calendar not there or a worker not of it.
async fn worker_picks(State(panel): State<Panel>, Ids(WorkerPath { id, worker }): Ids<WorkerPath>, Params(q): Params<GmbQuery>) -> ApiResult<Json<WorkerPicksDto>> {
	selected(&panel, id, q.gmb.as_ref()).await?;
	let w = panel.worker_picks(id, worker, q.gmb.as_ref().map(|g| g.0.as_slice()), Timestamp::now()).await?;
	let maturity = SignedDuration::from_hours(24 * i64::from(w.maturity_days));
	Ok(Json(WorkerPicksDto {
		joined_at: w.joined_at,
		memberships: w
			.memberships
			.into_iter()
			.map(|m| MembershipDto {
				calendar_id: m.calendar,
				name: m.name,
				rank: m.rank,
				routed: m.routed,
			})
			.collect(),
		picks: w
			.picks
			.into_iter()
			.map(|o| PickOutcomeDto {
				brand_id: o.brand,
				lead_id: o.lead,
				given_at: o.at,
				given: match o.given {
					Given::Picked { mode, p_ppm, candidates } => GivenDto::Pick { mode, p_ppm, candidates },
					Given::Operator { by_name, .. } => GivenDto::Operator { by_name },
					Given::Unrouted => GivenDto::None,
				},
				postal_code: o.area,
				start_at: o.start_at,
				status: o.status,
				still_theirs: o.still_theirs,
				commission: o.commission,
				billed: o.billed,
				paid: o.paid,
				matures_at: o.start_at.map(|s| s + maturity),
			})
			.collect(),
		series: w
			.series
			.into_iter()
			.map(|p| EvPointDto {
				at: p.at,
				ev_millicents: p.ev_millicents,
				score_millicents: p.score_millicents,
				measured_millicents: p.measured_millicents,
			})
			.collect(),
	}))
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
	/// Whether they cover the lead's area; false: an operator's call past it.
	covers: bool,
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
				covers: w.covers,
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

/// Every worker, by name; with `gmb`, those in a calendar holding a place linked to one of them.
async fn list_workers(State(panel): State<Panel>, Params(q): Params<GmbQuery>) -> ApiResult<Json<WorkersDto>> {
	Ok(Json(WorkersDto {
		workers: panel.workers(q.gmb.as_ref().map(|g| g.0.as_slice())).await?.into_iter().map(Into::into).collect(),
	}))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CoverageQuery {
	/// A UTC day.
	from: Date,
	/// A UTC day, included; at most 366 days from `from`.
	to: Date,
	gmb: Option<Gmbs>,
}

#[derive(JsonSchema, Serialize)]
#[schemars(rename = "LeadAreas")]
struct CoverageDto {
	calendars: Vec<CalendarAreasDto>,
}

#[derive(JsonSchema, Serialize)]
#[schemars(rename = "CalendarLeadAreas")]
struct CalendarAreasDto {
	calendar_id: i64,
	/// By postal code, the leads that said none last.
	areas: Vec<AreaDto>,
}

#[derive(JsonSchema, Serialize)]
#[schemars(rename = "LeadArea")]
struct AreaDto {
	/// Null: the leads that said none.
	postal_code: Option<PostalCode>,
	leads: u64,
	/// Of them, those whose job was done.
	completed: u64,
}

/// Each calendar's leads that came in on a day of `[from, to]`, counted as the funnel counts them,
/// by the postal code they said; who covers a code is the calendar's `workers`. With `gmb`, the
/// calendars holding a place linked to one of them, and those places' leads.
async fn coverage(State(panel): State<Panel>, Params(q): Params<CoverageQuery>) -> ApiResult<Json<CoverageDto>> {
	let (from, to) = crate::api::window(Some(q.from), Some(q.to))?;
	Ok(Json(CoverageDto {
		calendars: panel
			.areas(from, to, q.gmb.as_ref().map(|g| g.0.as_slice()))
			.await?
			.into_iter()
			.map(|(calendar_id, areas)| CalendarAreasDto {
				calendar_id,
				areas: areas
					.into_iter()
					.map(|a| AreaDto {
						postal_code: a.postal_code,
						leads: a.leads,
						completed: a.completed,
					})
					.collect(),
			})
			.collect(),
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
	/// The language of the page the customer sent the lead from, ISO 639-1: what they are written
	/// to in. Null: unknown (entered by hand, a messenger bot, a landing from before).
	locale: Option<CustomerLocale>,
	/// The brand as the customer knows it, from its landing; null: no landing of it has said.
	brand_name: Option<String>,
	/// IANA: the clock of its place's calendar; null: its place left every calendar since.
	time_zone: Option<String>,
	/// The caller's share there, in basis points; null: not agreed, their payment refused.
	commission_bp: Option<u32>,
	photos: Vec<JobPhotoDto>,
	payments: Vec<JobPaymentDto>,
}

#[derive(JsonSchema, Serialize)]
#[schemars(rename = "JobPhoto")]
struct JobPhotoDto {
	id: Uuid,
	role: PhotoRole,
	uploaded_at: Timestamp,
	/// Past its retention: its bytes are gone.
	purged: bool,
}

#[derive(JsonSchema, Serialize)]
#[schemars(rename = "JobPaymentRecord")]
struct JobPaymentDto {
	billed: i64,
	currency: String,
	method: Option<PaymentMethod>,
	at: Timestamp,
}

impl From<Job> for JobDto {
	fn from(j: Job) -> Self {
		let (a, time_zone) = (j.appointment, j.time_zone);
		let r = a.lead;
		Self {
			commission_bp: j.commission_bp,
			brand_name: j.brand_name,
			photos: j
				.photos
				.into_iter()
				.map(|p| JobPhotoDto {
					id: p.id,
					role: p.role,
					uploaded_at: p.uploaded_at,
					purged: p.purged_at.is_some(),
				})
				.collect(),
			payments: j
				.payments
				.into_iter()
				.map(|p| JobPaymentDto {
					billed: p.billed,
					currency: p.currency,
					method: p.method,
					at: p.at,
				})
				.collect(),
			brand: r.brand_id,
			lead_id: r.lead_id,
			location: r.location_id,
			booking: r.booking.into(),
			flow: r.flow,
			quoted_cents: r.quoted_cents,
			estimate_inputs: r.estimate_inputs,
			locale: r.locale,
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

#[derive(JsonSchema, Serialize)]
#[schemars(rename = "JobsMe")]
struct JobsMeDto {
	/// Who the caller is; null: no worker has their verified email.
	worker: Option<JobsMeWorkerDto>,
	/// The calendars they are a member of, as the calendars are listed.
	calendars: Vec<OwnCalendarDto>,
}

#[derive(JsonSchema, Serialize)]
#[schemars(rename = "JobsMeWorker")]
struct JobsMeWorkerDto {
	id: i64,
	name: String,
	email: String,
	phone: Option<String>,
}

/// A calendar of the caller's: their week, coverage and share there, and their own record in it.
#[derive(JsonSchema, Serialize)]
#[schemars(rename = "OwnCalendar")]
struct OwnCalendarDto {
	calendar_id: i64,
	name: String,
	time_zone: String,
	/// ISO 4217: what `record`'s money is counted in.
	currency: String,
	/// Given slots.
	active: bool,
	/// Their week, in the calendar's time zone.
	hours: Vec<OpeningHours>,
	time_off: Vec<TimeOff>,
	coverage: Coverage,
	/// Our share of what they collect, in basis points; null: not agreed, and their payments are
	/// refused.
	commission_bp: Option<u32>,
	/// The record counts the slots started in `[counted_from, counted_to)`.
	counted_from: Timestamp,
	counted_to: Timestamp,
	record: OwnRecordDto,
}

/// A worker's own counted assignments: closed done, no-show, still booked, with a payment, done
/// without one; what the payments billed and the commission they brought, in minor units.
#[derive(JsonSchema, Serialize)]
#[schemars(rename = "OwnRecord")]
struct OwnRecordDto {
	assignments: i64,
	done: u32,
	no_show: u32,
	open: u32,
	paid: u32,
	done_unpaid: u32,
	billed: i64,
	commission: i64,
}

/// Who the caller is, and where they work: each calendar's hours, coverage and share, and their
/// own record there. Nothing routing weighs them by against the others (rank, score, ev,
/// priority, the random share, the calendar's mean) is the worker's to read.
async fn jobs_me(State(panel): State<Panel>, caller: Caller) -> ApiResult<Json<JobsMeDto>> {
	panel.bind_worker(caller.user_id, &caller.email, caller.email_verified).await?;
	let Some((w, standings)) = panel.own_standing(caller.user_id, Timestamp::now()).await? else {
		return Ok(Json(JobsMeDto {
			worker: None,
			calendars: Vec::new(),
		}));
	};
	Ok(Json(JobsMeDto {
		worker: Some(JobsMeWorkerDto {
			id: w.id,
			name: w.name,
			email: w.email,
			phone: w.phone,
		}),
		calendars: standings
			.into_iter()
			.map(|s| {
				let [me] = <[_; 1]>::try_from(s.workers).expect("narrowed to the caller");
				OwnCalendarDto {
					calendar_id: s.calendar.id,
					name: s.calendar.name,
					time_zone: s.calendar.time_zone,
					currency: s.calendar.settings.routing.currency,
					active: me.member.active,
					hours: me.member.hours,
					time_off: me.member.time_off,
					coverage: me.member.coverage,
					commission_bp: me.member.commission_bp,
					counted_from: s.counted_from,
					counted_to: s.counted_to,
					record: OwnRecordDto {
						assignments: me.scored.assignments,
						done: me.done,
						no_show: me.no_show,
						open: me.open,
						paid: me.paid,
						done_unpaid: me.done_unpaid,
						billed: me.billed,
						commission: me.scored.value,
					},
				}
			})
			.collect(),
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
	/// What the worker says of it, at most 2 000 characters; kept with the customer's details.
	note: Option<String>,
}

/// The caller closes a slot given to them: done, with a `work` photo, or no show, on site with a
/// `door` photo.
///
/// 404 for a lead not theirs; 409 `not_booked` unless it is booked, `photo_required`,
/// `not_arrived` (a no-show without being on site).
async fn close_job(State(panel): State<Panel>, caller: Caller, Ids(LeadPath { brand, lead }): Ids<LeadPath>, Body(b): Body<JobStatusBody>) -> ApiResult<Json<Journaled>> {
	panel.bind_worker(caller.user_id, &caller.email, caller.email_verified).await?;
	let closed = match b.status {
		JobClosed::Done => Closed::Done,
		JobClosed::NoShow => Closed::NoShow,
	};
	let id = panel.close_job(caller.by, caller.user_id, &brand, &lead, closed, b.note, Timestamp::now()).await?;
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
	if q.keys().any(|k| !["from", "days", "postal_code"].contains(&k.as_str())) {
		return bad("only from, days and postal_code");
	}
	let area = match q.get("postal_code").map(|c| PostalCode::parse(c)) {
		Some(Err(_)) => return bad("postal_code is five digits"),
		Some(Ok(c)) => Some(c),
		None => None,
	};
	let (Ok(brand), Ok(slug)) = (BrandId::parse(&brand), LocationId::parse(&slug)) else {
		return Json(json!({})).into_response();
	};
	match panel.slots(&brand, &slug, from, days, area.as_ref(), Timestamp::now()).await {
		Ok(LiveSlots::Slots(s)) => Json(s).into_response(),
		Ok(LiveSlots::None) => Json(json!({})).into_response(),
		Ok(LiveSlots::Withdrawn) => (StatusCode::NOT_FOUND, Json(json!({ "error": "not_found" }))).into_response(),
		Err(e) => {
			crate::report(&e, "serving a place's slots to a site");
			(StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": "internal error" }))).into_response()
		}
	}
}
