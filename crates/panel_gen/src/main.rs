//! `nix run .#gen`: the TS the front end and the sites would otherwise re-type from the Rust —
//! the panel's own mirror in `frontend/src`, and the generated half of `@evinvest/sites-contract`
//! in `ts/sites-contract/src/generated`. The output is committed; the `generated` pre-commit
//! hook re-runs this and re-stages it.

mod wire;

use std::{fs, path::Path};

use ev_lib::{api::ErrorCode, ts_gen::Ts};
use panel::experiment::LiveExperiments;
use panel_core::{
	booking::{self, BookingStatus, DayPart, OperatorAction, PageProvider, Provider, Rejection},
	calendar::{self, Slots},
	event::may_write,
	experiment,
	fact::{self, LeadChannel, LeadFlow, LeadSuspect, Messenger},
	funnel::CONTACT_SLA,
	lead::Stage,
	place::{self, DayOfWeek, FIELDS, PlaceLive},
	pricing::{self, InputKind, PricingModel},
};
use sa_auth::{Hop, SourceKind};
use strum::VariantArray;

fn main() {
	let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
	contract(&root.join("ts/sites-contract/src/generated"));
	frontend(&root.join("frontend/src"));
}

/// `export const NAME = [...] as const;`: the words of a vocabulary whose type ts-rs declares.
fn words(name: &'static str, items: impl IntoIterator<Item = &'static str>) -> Ts {
	Ts::Value {
		name,
		value: items.into_iter().collect::<Vec<_>>().into(),
	}
}

fn value(name: &'static str, v: impl serde::Serialize) -> Ts {
	Ts::Value {
		name,
		value: serde_json::to_value(v).expect("a constant is plain data"),
	}
}

/// Each constant a module of its own, the types one module (erased), and an index of them:
/// a bundler keeps a module's every export once one is used, so a page bundles exactly the
/// constants it reads.
fn contract(dir: &Path) {
	fs::remove_dir_all(dir).expect("generated/ is the generator's alone");
	Ts::write(&dir.join("types.ts"), &[Ts::types::<(PricingModel, PlaceLive, LiveExperiments, Slots)>()]);
	let site_events = panel::wire::REGISTERED
		.iter()
		.filter(|(ty, ..)| may_write(SourceKind::Site, ty))
		.map(|(ty, version, _)| &*format!("{ty}@{version}").leak()) // Ts::Union takes &'static str; one-shot generator
		.collect();
	Ts::write(
		&dir.join("wire.ts"),
		&[
			Ts::Const {
				name: "SCHEMA",
				value: panel_contracts::SCHEMA,
			},
			wire::types(),
			Ts::Union {
				name: "SITE_EVENTS",
				ty: "SiteEventKey",
				items: site_events,
			},
		],
	);
	let constants = [
		Ts::Value {
			name: "PRICING_FORMAT",
			value: pricing::FORMAT.into(),
		},
		Ts::Const {
			name: "PRICING_CURRENCY",
			value: pricing::CURRENCY,
		},
		value("PRICING_LIMITS", pricing::LIMITS),
		Ts::Union {
			name: "INPUT_KINDS",
			ty: "PricingInputKind",
			items: InputKind::ALL.map(InputKind::as_str).into(),
		},
		words("BOOKING_PROVIDERS", Provider::ALL.map(Provider::as_str)),
		words("PAGE_PROVIDERS", PageProvider::ALL.map(PageProvider::as_str)),
		value("BOOKING_LIMITS", booking::LIMITS),
		Ts::Union {
			name: "BOOKING_REJECTIONS",
			ty: "BookingRejection",
			items: Rejection::ALL.map(Rejection::as_str).into(),
		},
		value("CALENDAR_LIMITS", calendar::LIMITS),
		value("JOB_LIMITS", booking::JOB_LIMITS),
		Ts::Union {
			name: "BOOKING_STATUSES",
			ty: "BookingStatus",
			items: BookingStatus::ALL.map(BookingStatus::as_str).into(),
		},
		Ts::Union {
			name: "DAY_PARTS",
			ty: "DayPart",
			items: DayPart::ALL.map(DayPart::as_str).into(),
		},
		words("DAYS", DayOfWeek::ALL.map(DayOfWeek::as_str)),
		words("MESSENGERS", Messenger::ALL.map(Messenger::as_str)),
		Ts::Union {
			name: "PLACE_FIELDS",
			ty: "PlaceField",
			items: FIELDS.into(),
		},
		value("PLACE_LIMITS", place::LIMITS),
		value("LEAD_LIMITS", fact::LIMITS),
		Ts::Union {
			name: "LEAD_CHANNELS",
			ty: "LeadChannel",
			items: LeadChannel::ALL.map(LeadChannel::as_str).into(),
		},
		Ts::Union {
			name: "SITE_CHANNELS",
			ty: "SiteChannel",
			items: LeadChannel::SITE.map(LeadChannel::as_str).into(),
		},
		Ts::Union {
			name: "LEAD_SUSPECTS",
			ty: "LeadSuspect",
			items: LeadSuspect::ALL.map(LeadSuspect::as_str).into(),
		},
		Ts::Union {
			name: "LEAD_FLOWS",
			ty: "LeadFlow",
			items: LeadFlow::ALL.map(LeadFlow::as_str).into(),
		},
		value("EXPERIMENT_LIMITS", experiment::LIMITS),
		Ts::Union {
			name: "PRICING_CODES",
			ty: "PricingCode",
			items: pricing::Code::ALL.map(pricing::Code::as_str).into(),
		},
		Ts::Union {
			name: "BOOKING_CODES",
			ty: "BookingCode",
			items: booking::Code::ALL.map(booking::Code::as_str).into(),
		},
		Ts::Union {
			name: "PLACE_CODES",
			ty: "PlaceCode",
			items: place::Code::ALL.map(place::Code::as_str).into(),
		},
	];
	let mut modules = vec!["types".to_owned(), "wire".to_owned()];
	for ts in constants {
		let (Ts::Value { name, .. } | Ts::Const { name, .. } | Ts::Union { name, .. }) = &ts else {
			unreachable!("a constant")
		};
		let module = name.to_lowercase().replace('_', "-");
		Ts::write(&dir.join(format!("{module}.ts")), &[ts]);
		modules.push(module);
	}
	modules.sort();
	let index: String = modules.iter().map(|m| format!("export * from \"./{m}.js\";\n")).collect();
	fs::write(dir.join("index.ts"), format!("// AUTO-GENERATED by `nix run .#gen` — do not edit.\n\n{index}")).expect("write the generated index");
}

/// The panel's own: what only its front end reads. `/api/v1`'s document, from which the front end's
/// client is generated (`npm run gen:api`) and which the conductor vendors.
fn frontend(root: &Path) {
	let document = serde_json::to_value(panel_server::http::document()).expect("a document serializes");
	let path = root.join("shared/api/openapi.json");
	fs::write(&path, serde_json::to_string_pretty(&document).expect("JSON") + "\n").expect("write the document");
	println!("wrote {}", path.display());
	Ts::write(
		&root.join("shared/api/hop.generated.ts"),
		&[Ts::Value {
			name: "HOP",
			value: Hop::VARIANTS
				.iter()
				.map(|&code| {
					(
						serde_json::to_value(code).expect("a code is its word").as_str().expect("snake_case words").to_owned(),
						code.status().as_u16().into(),
					)
				})
				.collect::<serde_json::Map<_, _>>()
				.into(),
		}],
	);
	Ts::write(
		&root.join("shared/lib/views.generated.ts"),
		&[Ts::Value {
			name: "VIEWS",
			value: document["x-views"].clone(),
		}],
	);
	Ts::write(
		&root.join("entities/lead/model/generated.ts"),
		&[
			Ts::Value {
				name: "CONTACT_SLA_SECONDS",
				value: CONTACT_SLA.as_secs().into(),
			},
			Ts::Value {
				name: "MOVES",
				value: Stage::ALL
					.iter()
					.map(|&stage| (stage.as_str().to_owned(), stage.moves().iter().map(|s| s.as_str()).collect::<Vec<_>>().into()))
					.collect::<serde_json::Map<_, _>>()
					.into(),
			},
			Ts::Value {
				name: "BOOKING_ACTIONS",
				value: BookingStatus::ALL
					.iter()
					.map(|&status| {
						let allowed = OperatorAction::ALL.into_iter().filter(|&a| status.allows(a)).map(OperatorAction::as_str);
						(status.as_str().to_owned(), allowed.collect::<Vec<_>>().into())
					})
					.collect::<serde_json::Map<_, _>>()
					.into(),
			},
		],
	);
}
