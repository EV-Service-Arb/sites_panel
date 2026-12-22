//! What `@evinvest/sites-contract/checks` runs: panel_core's own checks, JSON in and JSON out, in
//! the shapes the package answers (`{path, code}` problems).

use panel_core::{booking, place::PlaceLive, pricing::PricingModel};
use serde_json::{Value, json};
use wasm_bindgen::prelude::*;

fn read(body: &str) -> Value {
	serde_json::from_str(body).expect("the package passes JSON.stringify's output")
}

#[wasm_bindgen(js_name = checkPlaceLive)]
pub fn check_place_live(body: &str) -> String {
	let (live, problems) = PlaceLive::check(&read(body));
	let problems: Vec<Value> = problems.iter().map(|p| json!({"path": p.path, "code": p.reason.as_str()})).collect();
	json!({"live": live, "problems": problems}).to_string()
}

#[wasm_bindgen(js_name = checkPricingModel)]
pub fn check_pricing_model(value: &str, locales: Vec<String>) -> String {
	match PricingModel::parse_for(&read(value), &locales) {
		Ok(model) => json!({"problems": [], "model": model.to_json()}),
		Err(problems) => {
			let problems: Vec<Value> = problems.iter().map(|p| json!({"path": p.path, "code": p.code, "vars": p.vars})).collect();
			json!({"problems": problems, "model": null})
		}
	}
	.to_string()
}

#[wasm_bindgen(js_name = checkBookingConfig)]
pub fn check_booking_config(v: &str) -> String {
	match booking::check_config(&read(v)) {
		Ok(config) => json!({"problems": [], "config": config}),
		Err(problems) => {
			let problems: Vec<Value> = problems.iter().map(|p| json!({"path": p.path, "code": p.code})).collect();
			json!({"problems": problems, "config": null})
		}
	}
	.to_string()
}
