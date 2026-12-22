//! A brand's price list as data: what an `estimate` need costs for a set of enum answers, and
//! what a `fixed` need costs outright. The panel stores it, serves it to the sites, and prices
//! the editor's preview with [`price_of`]; the sites price with `@evinvest/sites-contract`'s
//! `priceOf`. Both are held to `contracts/vectors/pricing` (its README is the normative text).
//!
//! Problems are named by path from the model's root (`needs.standard.inputs[2]`) and a
//! [`Code`]. JSON objects are read into sorted maps here, in insertion order in TS, so when a
//! model has several problems the first one named may differ — never which there are.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Serialize, Serializer};
use serde_json::{Map, Value};
use ts_rs::TS;

use crate::{Invalid, safe_integer};

/// The model's format; a model of another is refused whole.
pub const FORMAT: i64 = 1;
/// Euros, all taxes included: the only currency a model may be in today.
pub const CURRENCY: &str = "EUR";

/// The locales a brand's sites speak until told otherwise: both landings are French and English.
pub const DEFAULT_LOCALES: [&str; 2] = ["fr", "en"];
/// More than any site will speak; a bound, not a plan.
pub const MAX_LOCALES: usize = 8;

pub const LIMITS: Limits = Limits {
	max_label: 120,
	max_inputs: 32,
	max_options: 32,
	max_needs: 64,
	max_need_inputs: 12,
	max_price_cents: 100_000_000,
	max_multiply_bp: 100_000,
	max_discount_bp: 10_000,
	slug: "^[a-z0-9_-]{1,40}$",
	locale: "^[a-z]{2}(-[A-Z]{2})?$",
};

/// 10 000 basis points: ×1.
const BP: i64 = 10_000;

/// A label per locale (`{fr: "Studio", en: "Studio"}`); the page picks its own.
pub type Labels = BTreeMap<String, String>;

/// The answers to an estimate's inputs: input id → option id.
pub type PricingInputs = BTreeMap<String, String>;

/// The model's limits. Every amount, and every step of the dearest combination, stays at or
/// under `max_price_cents`, so each product fits a double exactly and an `i64` with room to
/// spare.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Limits {
	pub max_label: usize,
	pub max_inputs: usize,
	pub max_options: usize,
	pub max_needs: usize,
	/// Per need: what a lead's `estimate_inputs` may carry.
	pub max_need_inputs: usize,
	pub max_price_cents: i64,
	/// ×10 at most.
	pub max_multiply_bp: i64,
	pub max_discount_bp: i64,
	/// An id, an option or a need: `^[a-z0-9_-]{1,40}$`.
	pub slug: &'static str,
	/// A label's locale: `fr`, `en`, `fr-FR`.
	pub locale: &'static str,
}

/// `format`, always [`FORMAT`]: a model of another is not one.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Format;

impl Serialize for Format {
	fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
		s.serialize_i64(FORMAT)
	}
}

impl schemars::JsonSchema for Format {
	fn schema_name() -> std::borrow::Cow<'static, str> {
		"PricingFormat".into()
	}

	fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
		schemars::json_schema!({ "const": FORMAT })
	}
}

/// `currency`, always [`CURRENCY`].
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Currency;

impl Serialize for Currency {
	fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
		s.serialize_str(CURRENCY)
	}
}

impl schemars::JsonSchema for Currency {
	fn schema_name() -> std::borrow::Cow<'static, str> {
		"PricingCurrency".into()
	}

	fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
		schemars::json_schema!({ "const": CURRENCY })
	}
}

/// Adds `addCents` to the base.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, TS, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AddOption {
	pub id: String,
	pub labels: Labels,
	#[ts(type = "number")]
	pub add_cents: i64,
}

/// The subtotal times `multiplyBp`, in basis points: 11 000 is ×1.1.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, TS, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MultiplyOption {
	pub id: String,
	pub labels: Labels,
	#[ts(type = "number")]
	pub multiply_bp: i64,
}

/// `discountBp` taken off the subtotal, in basis points: 1 000 is 10 % off.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, TS, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DiscountOption {
	pub id: String,
	pub labels: Labels,
	#[ts(type = "number")]
	pub discount_bp: i64,
}

/// An enum the visitor answers: bedrooms, a surface band, a zone, a frequency. Its kind says
/// what its options do, and when: every `add` first, then every `multiply`, then every
/// `discount`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, TS, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum PricingInput {
	Add { id: String, labels: Labels, options: Vec<AddOption> },
	Multiply { id: String, labels: Labels, options: Vec<MultiplyOption> },
	Discount { id: String, labels: Labels, options: Vec<DiscountOption> },
}
impl PricingInput {
	pub fn id(&self) -> &str {
		match self {
			Self::Add { id, .. } | Self::Multiply { id, .. } | Self::Discount { id, .. } => id,
		}
	}

	pub fn kind(&self) -> InputKind {
		match self {
			Self::Add { .. } => InputKind::Add,
			Self::Multiply { .. } => InputKind::Multiply,
			Self::Discount { .. } => InputKind::Discount,
		}
	}

	pub fn labels(&self) -> &Labels {
		match self {
			Self::Add { labels, .. } | Self::Multiply { labels, .. } | Self::Discount { labels, .. } => labels,
		}
	}

	/// Each option's id, labels and effect, in the unit [`PricingInput::kind`] says.
	pub fn options(&self) -> Vec<(&str, &Labels, i64)> {
		match self {
			Self::Add { options, .. } => options.iter().map(|o| (o.id.as_str(), &o.labels, o.add_cents)).collect(),
			Self::Multiply { options, .. } => options.iter().map(|o| (o.id.as_str(), &o.labels, o.multiply_bp)).collect(),
			Self::Discount { options, .. } => options.iter().map(|o| (o.id.as_str(), &o.labels, o.discount_bp)).collect(),
		}
	}

	fn new(kind: InputKind, id: String, labels: Labels, options: Vec<(String, Labels, i64)>) -> Self {
		match kind {
			InputKind::Add => Self::Add {
				id,
				labels,
				options: options.into_iter().map(|(id, labels, add_cents)| AddOption { id, labels, add_cents }).collect(),
			},
			InputKind::Multiply => Self::Multiply {
				id,
				labels,
				options: options.into_iter().map(|(id, labels, multiply_bp)| MultiplyOption { id, labels, multiply_bp }).collect(),
			},
			InputKind::Discount => Self::Discount {
				id,
				labels,
				options: options.into_iter().map(|(id, labels, discount_bp)| DiscountOption { id, labels, discount_bp }).collect(),
			},
		}
	}
}

vocabulary! {
	/// What an input's options do to the price.
	pub enum InputKind, "add, multiply or discount" {
		Add => "add",
		Multiply => "multiply",
		Discount => "discount",
	}
}

impl InputKind {
	/// The field an option of this kind carries its effect in.
	pub fn effect_field(self) -> &'static str {
		match self {
			Self::Add => "addCents",
			Self::Multiply => "multiplyBp",
			Self::Discount => "discountBp",
		}
	}

	fn effect_max(self) -> i64 {
		match self {
			Self::Add => LIMITS.max_price_cents,
			Self::Multiply => LIMITS.max_multiply_bp,
			Self::Discount => LIMITS.max_discount_bp,
		}
	}
}

/// How one need is priced.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, TS, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "lowercase", rename_all_fields = "camelCase")]
pub enum NeedPricing {
	/// A base and the inputs the visitor answers, in the order the form asks them.
	Estimate {
		#[ts(type = "number")]
		base_cents: i64,
		inputs: Vec<String>,
	},
	/// One price, exactly: neither rounded nor raised to the minimum.
	Fixed {
		#[ts(type = "number")]
		cents: i64,
	},
}

/// A checked model, in its wire shape: every value within the limits, which keeps a price
/// within an `i64` and a double alike. Only [`PricingModel::parse`] makes one.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, TS, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PricingModel {
	#[ts(type = "1")]
	pub format: Format,
	#[ts(type = "\"EUR\"")]
	pub currency: Currency,
	/// `YYYY-MM-DD`, a day the calendar has: when the prices hold from. Stored with every lead
	/// priced by it.
	pub valid_from: String,
	/// The estimate's total is rounded half up to a multiple of this (1 = to the cent).
	#[ts(type = "number")]
	pub round_to_cents: i64,
	/// An estimate never comes out below this, after the rounding.
	#[ts(type = "number")]
	pub minimum_cents: i64,
	pub inputs: Vec<PricingInput>,
	/// By the brand's need slug; a need not here is a quote.
	pub needs: BTreeMap<String, NeedPricing>,
}
impl PricingModel {
	/// The model `value` is, or every reason it is not one: taken whole or not at all, unknown
	/// fields refused rather than ignored.
	pub fn parse(value: &Value) -> Result<Self, Vec<Problem>> {
		let mut c = Check::default();
		let Some(v) = value.as_object() else {
			c.fail("", Code::Object, []);
			return Err(c.problems);
		};
		c.keys("", v, &["format", "currency", "validFrom", "roundToCents", "minimumCents", "inputs", "needs"]);
		if v.get("format").and_then(safe_integer) != Some(FORMAT) {
			c.fail("format", Code::Format, [("format", FORMAT.into())]);
		}
		if v.get("currency").and_then(Value::as_str) != Some(CURRENCY) {
			c.fail("currency", Code::Currency, [("currency", CURRENCY.into())]);
		}
		let valid_from = v.get("validFrom").and_then(Value::as_str).filter(|d| is_date(d));
		if valid_from.is_none() {
			c.fail("validFrom", Code::Date, []);
		}
		let round_to_cents = c.int("roundToCents", v.get("roundToCents"), 1, LIMITS.max_price_cents);
		let minimum_cents = c.int("minimumCents", v.get("minimumCents"), 0, LIMITS.max_price_cents);
		let listed = c.list("inputs", v.get("inputs"), 0, LIMITS.max_inputs);
		let inputs: Vec<PricingInput> = listed.iter().enumerate().filter_map(|(i, input)| c.input(&format!("inputs[{i}]"), input)).collect();
		c.unique("inputs", inputs.iter().map(PricingInput::id));
		let mut needs = BTreeMap::new();
		match v.get("needs").and_then(Value::as_object) {
			None => c.fail("needs", Code::Object, []),
			Some(entries) => {
				if entries.len() > LIMITS.max_needs {
					c.fail("needs", Code::List, [("min", 0.into()), ("max", LIMITS.max_needs.into())]);
				}
				for (slug, need) in entries {
					let path = format!("needs.{slug}");
					if InputId::parse(slug).is_err() {
						c.fail(&path, Code::Slug, []);
					}
					if let Some(pricing) = c.need(&path, need, &inputs) {
						needs.insert(slug.clone(), pricing);
					}
				}
			}
		}
		if !c.problems.is_empty() {
			return Err(c.problems);
		}
		for (slug, pricing) in &needs {
			if let NeedPricing::Estimate { base_cents, inputs: asked } = pricing {
				c.dearest(&format!("needs.{slug}"), *base_cents, asked, &inputs);
			}
		}
		match valid_from {
			Some(valid_from) if c.problems.is_empty() => Ok(Self {
				format: Format,
				currency: Currency,
				valid_from: valid_from.to_owned(),
				round_to_cents,
				minimum_cents,
				inputs,
				needs,
			}),
			_ => Err(c.problems),
		}
	}

	/// A model a site can show: valid, and every input and option labelled in each of
	/// `locales` — a site refuses a model with an option it has no words for.
	pub fn parse_for(value: &Value, locales: &[String]) -> Result<Self, Vec<Problem>> {
		let model = Self::parse(value)?;
		let missing = model.unlabelled(locales);
		if missing.is_empty() { Ok(model) } else { Err(missing) }
	}

	/// Every label `locales` lacks, at the path the label would be.
	pub fn unlabelled(&self, locales: &[String]) -> Vec<Problem> {
		let mut out = Vec::new();
		let mut labelled = |path: String, labels: &Labels| {
			for locale in locales {
				if !labels.contains_key(locale) {
					out.push(Problem {
						path: format!("{path}.labels.{locale}"),
						code: Code::LabelMissing,
						vars: BTreeMap::from([("locale", locale.as_str().into())]),
					});
				}
			}
		};
		for (i, input) in self.inputs.iter().enumerate() {
			labelled(format!("inputs[{i}]"), input.labels());
			for (j, (_, labels, _)) in input.options().into_iter().enumerate() {
				labelled(format!("inputs[{i}].options[{j}]"), labels);
			}
		}
		out
	}

	/// The model in its wire shape; [`PricingModel::parse`] reads it back unchanged.
	pub fn to_json(&self) -> Value {
		serde_json::to_value(self).expect("a model is plain data")
	}
}

vocabulary! {
	/// Why a model, or a part of it, is refused.
	#[schemars(rename = "PricingCode")]
	pub enum Code, "not a pricing problem code" {
		Object => "object",
		Missing => "missing",
		UnknownField => "unknownField",
		Format => "format",
		Currency => "currency",
		Date => "date",
		Int => "int",
		Slug => "slug",
		Labels => "labels",
		Locale => "locale",
		Label => "label",
		List => "list",
		Duplicate => "duplicate",
		Kind => "kind",
		NeedKind => "needKind",
		NoInput => "noInput",
		Dearest => "dearest",
		LabelMissing => "labelMissing",
	}
}

/// One thing wrong with a model: where (`inputs[0].options[2].addCents`, `""` for the model
/// itself), the code, and what the code's words need (`{min, max}`, `{id}`, `{locale}`).
#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
	pub path: String,
	pub code: Code,
	pub vars: BTreeMap<&'static str, Value>,
}

impl Problem {
	pub fn why(&self) -> String {
		let var = |k: &str| match self.vars.get(k).expect("set with the code") {
			Value::String(s) => s.clone(),
			v => v.to_string(),
		};
		match self.code {
			Code::Object => "an object".into(),
			Code::Missing => "missing".into(),
			Code::UnknownField => "unknown field".into(),
			Code::Format => var("format"),
			Code::Currency => var("currency"),
			Code::Date => "a date, YYYY-MM-DD".into(),
			Code::Int => format!("an integer from {} to {}", var("min"), var("max")),
			Code::Slug => "a slug, [a-z0-9_-]{1,40}".into(),
			Code::Labels => "an object of labels by locale, at least one".into(),
			Code::Locale => "not a locale (fr, en, fr-FR)".into(),
			Code::Label => format!("a label of 1 to {} characters", var("max")),
			Code::List => format!("a list of {} to {}", var("min"), var("max")),
			Code::Duplicate => format!("\"{}\" is listed twice", var("id")),
			Code::Kind => "add, multiply or discount".into(),
			Code::NeedKind => "estimate or fixed".into(),
			Code::NoInput => format!("no input \"{}\"", var("id")),
			Code::Dearest => format!("its dearest combination passes {} cents", var("max")),
			Code::LabelMissing => format!("no \"{}\" label", var("locale")),
		}
	}
}

impl std::fmt::Display for Problem {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		write!(f, "{}: {}", if self.path.is_empty() { "model" } else { &self.path }, self.why())
	}
}

impl std::error::Error for Problem {}

/// `YYYY-MM-DD` of ASCII digits, and a day the (proleptic Gregorian) calendar has.
pub fn is_date(s: &str) -> bool {
	let b = s.as_bytes();
	let digits = |r: std::ops::Range<usize>| b[r].iter().all(u8::is_ascii_digit);
	if b.len() != 10 || b[4] != b'-' || b[7] != b'-' || !digits(0..4) || !digits(5..7) || !digits(8..10) {
		return false;
	}
	let num = |r: std::ops::Range<usize>| b[r].iter().fold(0u32, |n, d| n * 10 + u32::from(d - b'0'));
	let (year, month, day) = (num(0..4), num(5..7), num(8..10));
	let leap = (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400);
	let days = match month {
		1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
		4 | 6 | 9 | 11 => 30,
		2 if leap => 29,
		2 => 28,
		_ => return false,
	};
	(1..=days).contains(&day)
}

/// `cents × bp / 10 000`, rounded half up to the cent: `floor((cents × bp + 5 000) / 10 000)`.
/// Every operand is non-negative in a checked model, so the floor is the integer division.
pub fn mul_bp(cents: i64, bp: i64) -> i64 {
	let n = i128::from(cents) * i128::from(bp) + i128::from(BP / 2);
	i64::try_from(n / i128::from(BP)).expect("a checked model keeps every step within MAX_PRICE_CENTS × 10")
}

/// Half up to a multiple of `step` (≥ 1).
pub fn round_to(cents: i64, step: i64) -> i64 {
	let rest = cents % step;
	if rest * 2 >= step { cents - rest + step } else { cents - rest }
}

/// What `need` costs for these answers, in cents:
///
/// 1. the need's base, plus every `add` input, in the need's input order;
/// 2. times every `multiply` input, in order, each product rounded half up to the cent at once;
/// 3. every `discount` input, in order, as a multiplication by `10 000 − discountBp`, rounded
///    the same way;
/// 4. the total rounded half up to a multiple of `roundToCents`;
/// 5. raised to `minimumCents`.
///
/// A `fixed` need is its price, as is. `None`: the need is not priced, or one of its inputs is
/// unanswered or answered with an option it does not have — never a guess. Answers to inputs
/// the need does not ask are ignored.
pub fn price_of(model: &PricingModel, need: &str, answers: &PricingInputs) -> Option<i64> {
	let (base_cents, asked) = match model.needs.get(need)? {
		NeedPricing::Fixed { cents } => return Some(*cents),
		NeedPricing::Estimate { base_cents, inputs } => (*base_cents, inputs),
	};
	let mut chosen = Vec::with_capacity(asked.len());
	for id in asked {
		let input = model.inputs.iter().find(|i| i.id() == id)?;
		let answer = answers.get(id)?;
		let (.., effect) = input.options().into_iter().find(|(o, ..)| o == answer)?;
		chosen.push((input.kind(), effect));
	}
	let of = |kind: InputKind| chosen.iter().filter(move |(k, _)| *k == kind).map(|(_, effect)| *effect);
	let mut total = base_cents;
	total += of(InputKind::Add).sum::<i64>();
	for bp in of(InputKind::Multiply) {
		total = mul_bp(total, bp);
	}
	for bp in of(InputKind::Discount) {
		total = mul_bp(total, BP - bp);
	}
	Some(round_to(total, model.round_to_cents).max(model.minimum_cents))
}

/// A brand's locales as given (`fr,en`): 1 to [`MAX_LOCALES`], each a locale, each once — the
/// languages every label of its model must be in.
pub fn parse_locales<'a>(raw: impl IntoIterator<Item = &'a str>) -> Result<Vec<String>, Invalid> {
	let mut out: Vec<String> = Vec::new();
	for locale in raw {
		let locale = locale.trim();
		if LocaleTag::parse(locale).is_err() {
			return Err(Invalid::new(format!("{locale:?} is not a locale like fr, en or fr-FR")));
		}
		if out.iter().any(|l| l == locale) {
			return Err(Invalid::new(format!("{locale} is listed twice")));
		}
		out.push(locale.to_owned());
	}
	if out.is_empty() || out.len() > MAX_LOCALES {
		return Err(Invalid::new(format!("a brand speaks 1 to {MAX_LOCALES} locales")));
	}
	Ok(out)
}

pub fn default_locales() -> Vec<String> {
	DEFAULT_LOCALES.iter().map(|l| (*l).to_owned()).collect()
}

fn at(path: &str, key: &str) -> String {
	if path.is_empty() { key.to_owned() } else { format!("{path}.{key}") }
}

vocabulary! {
	/// A part of a model a change names, in the model's order.
	pub enum ModelPart, "not one of validFrom, general, inputs, needs" {
		ValidFrom => "validFrom",
		/// `roundToCents` and `minimumCents`.
		General => "general",
		Inputs => "inputs",
		Needs => "needs",
	}
}

impl ModelPart {
	/// What `after` changed of `before`, both models in their wire shape; none for the same
	/// model saved again.
	pub fn changed(before: &Value, after: &Value) -> Vec<Self> {
		fn of(m: &Value, part: ModelPart) -> [Option<&Value>; 2] {
			match part {
				ModelPart::ValidFrom => [m.get("validFrom"), None],
				ModelPart::General => [m.get("roundToCents"), m.get("minimumCents")],
				ModelPart::Inputs => [m.get("inputs"), None],
				ModelPart::Needs => [m.get("needs"), None],
			}
		}
		Self::ALL.into_iter().filter(|&part| of(before, part) != of(after, part)).collect()
	}
}

checked_str!(
	/// An input's, an option's or a need's id in a model, and so a lead's `estimate_inputs`' keys and
	/// values: `^[a-z0-9_-]{1,40}$`.
	pub struct InputId,
	pattern = LIMITS.slug,
	example = "bedrooms",
	refused = "not a slug, [a-z0-9_-]{1,40}",
	|s| (1..=40).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
);

checked_str!(
	/// A label's locale: `fr`, `en`, `fr-FR`.
	pub struct LocaleTag,
	pattern = LIMITS.locale,
	example = "fr",
	refused = "not a locale like fr, en or fr-FR",
	|s| {
		let b = s.as_bytes();
		let lang = |b: &[u8]| b.iter().all(u8::is_ascii_lowercase);
		match b.len() {
			2 => lang(b),
			5 => lang(&b[..2]) && b[2] == b'-' && b[3..].iter().all(u8::is_ascii_uppercase),
			_ => false,
		}
	}
);

/// Text as JavaScript counts it: in UTF-16 code units.
fn js_len(s: &str) -> usize {
	s.encode_utf16().count()
}

#[derive(Default)]
struct Check {
	problems: Vec<Problem>,
}

impl Check {
	fn fail<const N: usize>(&mut self, path: impl Into<String>, code: Code, vars: [(&'static str, Value); N]) {
		self.problems.push(Problem {
			path: path.into(),
			code,
			vars: BTreeMap::from(vars),
		});
	}

	/// Only these keys, all of them required.
	fn keys(&mut self, path: &str, v: &Map<String, Value>, required: &[&str]) {
		for key in required {
			if !v.contains_key(*key) {
				self.fail(at(path, key), Code::Missing, []);
			}
		}
		for key in v.keys() {
			if !required.contains(&key.as_str()) {
				self.fail(at(path, key), Code::UnknownField, []);
			}
		}
	}

	fn int(&mut self, path: &str, v: Option<&Value>, min: i64, max: i64) -> i64 {
		match v.and_then(safe_integer) {
			Some(n) if (min..=max).contains(&n) => n,
			_ => {
				self.fail(path, Code::Int, [("min", min.into()), ("max", max.into())]);
				min
			}
		}
	}

	fn slug(&mut self, path: &str, v: Option<&Value>) -> String {
		match v.and_then(Value::as_str) {
			Some(s) if InputId::parse(s).is_ok() => s.to_owned(),
			_ => {
				self.fail(path, Code::Slug, []);
				String::new()
			}
		}
	}

	fn labels(&mut self, path: &str, v: Option<&Value>) -> Labels {
		let Some(m) = v.and_then(Value::as_object).filter(|m| !m.is_empty()) else {
			self.fail(path, Code::Labels, []);
			return Labels::new();
		};
		let mut out = Labels::new();
		for (locale, text) in m {
			if LocaleTag::parse(locale).is_err() {
				self.fail(at(path, locale), Code::Locale, []);
				continue;
			}
			match text.as_str() {
				Some(t) if !t.trim().is_empty() && js_len(t) <= LIMITS.max_label => {
					out.insert(locale.clone(), t.to_owned());
				}
				_ => self.fail(at(path, locale), Code::Label, [("max", LIMITS.max_label.into())]),
			}
		}
		out
	}

	fn list<'a>(&mut self, path: &str, v: Option<&'a Value>, min: usize, max: usize) -> &'a [Value] {
		match v.and_then(Value::as_array) {
			Some(a) if (min..=max).contains(&a.len()) => a,
			_ => {
				self.fail(path, Code::List, [("min", min.into()), ("max", max.into())]);
				&[]
			}
		}
	}

	fn unique<'a>(&mut self, path: &str, ids: impl IntoIterator<Item = &'a str>) {
		let mut seen = BTreeSet::new();
		if let Some(dup) = ids.into_iter().filter(|id| !id.is_empty()).find(|id| !seen.insert(*id)) {
			self.fail(path, Code::Duplicate, [("id", dup.into())]);
		}
	}

	fn input(&mut self, path: &str, v: &Value) -> Option<PricingInput> {
		let Some(v) = v.as_object() else {
			self.fail(path, Code::Object, []);
			return None;
		};
		self.keys(path, v, &["id", "kind", "labels", "options"]);
		let id = self.slug(&at(path, "id"), v.get("id"));
		let labels = self.labels(&at(path, "labels"), v.get("labels"));
		let Some(kind) = v.get("kind").and_then(Value::as_str).and_then(|k| InputKind::parse(k).ok()) else {
			self.fail(at(path, "kind"), Code::Kind, []);
			return None;
		};
		let effect = kind.effect_field();
		let mut options = Vec::new();
		for (i, o) in self.list(&at(path, "options"), v.get("options"), 1, LIMITS.max_options).iter().enumerate() {
			let there = format!("{path}.options[{i}]");
			let Some(o) = o.as_object() else {
				self.fail(&there, Code::Object, []);
				options.push((String::new(), Labels::new(), 0));
				continue;
			};
			self.keys(&there, o, &["id", "labels", effect]);
			options.push((
				self.slug(&at(&there, "id"), o.get("id")),
				self.labels(&at(&there, "labels"), o.get("labels")),
				self.int(&at(&there, effect), o.get(effect), 0, kind.effect_max()),
			));
		}
		self.unique(&at(path, "options"), options.iter().map(|(id, ..)| id.as_str()));
		Some(PricingInput::new(kind, id, labels, options))
	}

	fn need(&mut self, path: &str, v: &Value, inputs: &[PricingInput]) -> Option<NeedPricing> {
		let Some(v) = v.as_object() else {
			self.fail(path, Code::Object, []);
			return None;
		};
		match v.get("kind").and_then(Value::as_str) {
			Some("fixed") => {
				self.keys(path, v, &["kind", "cents"]);
				return Some(NeedPricing::Fixed {
					cents: self.int(&at(path, "cents"), v.get("cents"), 0, LIMITS.max_price_cents),
				});
			}
			Some("estimate") => {}
			_ => {
				self.fail(at(path, "kind"), Code::NeedKind, []);
				return None;
			}
		}
		self.keys(path, v, &["kind", "baseCents", "inputs"]);
		let base_cents = self.int(&at(path, "baseCents"), v.get("baseCents"), 0, LIMITS.max_price_cents);
		let listed = self.list(&at(path, "inputs"), v.get("inputs"), 0, LIMITS.max_need_inputs);
		let ids: Vec<String> = listed.iter().enumerate().map(|(i, id)| self.slug(&format!("{path}.inputs[{i}]"), Some(id))).collect();
		self.unique(&at(path, "inputs"), ids.iter().map(String::as_str));
		for (i, id) in ids.iter().enumerate() {
			if !id.is_empty() && !inputs.iter().any(|input| input.id() == id) {
				self.fail(format!("{path}.inputs[{i}]"), Code::NoInput, [("id", id.as_str().into())]);
			}
		}
		Some(NeedPricing::Estimate { base_cents, inputs: ids })
	}

	/// The dearest answer to every input — each effect only raises the price with its value,
	/// and rounding half up is monotonic — walked step by step: if no step of it passes the
	/// cap, no combination does.
	fn dearest(&mut self, path: &str, base_cents: i64, asked: &[String], inputs: &[PricingInput]) {
		let asked: Vec<&PricingInput> = asked.iter().filter_map(|id| inputs.iter().find(|i| i.id() == id)).collect();
		let max = |i: &PricingInput| match i.kind() {
			InputKind::Add | InputKind::Multiply => i.options().iter().map(|(.., effect)| *effect).max().expect("an input has an option at least"),
			InputKind::Discount => 0,
		};
		let mut total = base_cents;
		let mut over = total > LIMITS.max_price_cents;
		for i in asked.iter().filter(|i| i.kind() == InputKind::Add) {
			total += max(i);
			over |= total > LIMITS.max_price_cents;
		}
		for i in asked.iter().filter(|i| i.kind() == InputKind::Multiply) {
			total = mul_bp(total, max(i));
			over |= total > LIMITS.max_price_cents;
		}
		if over {
			self.fail(path, Code::Dearest, [("max", LIMITS.max_price_cents.into())]);
		}
	}
}

#[cfg(test)]
mod tests {
	use serde_json::json;

	use super::*;

	#[test]
	fn arithmetic() {
		assert_eq!(mul_bp(101, 15_000), 152, "151.5 half up");
		assert_eq!(mul_bp(105, 9_000), 95, "94.5 half up");
		assert_eq!(mul_bp(105, 6_667), 70);
		assert_eq!(round_to(18_750, 100), 18_800);
		assert_eq!(round_to(8_415, 100), 8_400);
		assert_eq!(round_to(7, 5), 5);
		assert_eq!(round_to(8, 5), 10);
		assert_eq!(round_to(1234, 1), 1234);
	}

	#[test]
	fn dates_slugs_locales() {
		for ok in ["2026-10-01", "2024-02-29", "2000-02-29", "0000-01-01"] {
			assert!(is_date(ok), "{ok}");
		}
		for bad in ["2026-02-29", "1900-02-29", "2026-13-01", "2026-00-10", "2026-10-1", "2026-10-01T00:00:00Z", "２０２６-10-01"] {
			assert!(!is_date(bad), "{bad}");
		}
		let slug = |s: &str| InputId::parse(s).is_ok();
		assert!(slug("a-b_1"));
		assert!(!slug("A"));
		assert!(!slug(""));
		assert!(!slug(&"a".repeat(41)));
		let locale = |s: &str| LocaleTag::parse(s).is_ok();
		assert!(locale("fr"));
		assert!(locale("fr-FR"));
		assert!(!locale("FR"));
		assert!(!locale("fr-fr"));
		assert!(!locale("fra"));
		assert_eq!(parse_locales("fr,en".split(',')).unwrap(), ["fr", "en"]);
		assert!(parse_locales(["fr", "fr"]).is_err());
		assert!(parse_locales([]).is_err());
		assert!(parse_locales(["french"]).is_err());
	}

	#[test]
	fn integers_as_javascript_reads_them() {
		assert_eq!(safe_integer(&json!(100.0)), Some(100));
		assert_eq!(safe_integer(&serde_json::from_str::<Value>("1e2").unwrap()), Some(100));
		assert_eq!(safe_integer(&json!(1.5)), None);
		assert_eq!(safe_integer(&json!(u64::MAX)), None);
		assert_eq!(safe_integer(&json!("100")), None);
	}
}
