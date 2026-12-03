//! Parcel versus LTL decider. Pure functions; money is integer cents.
//! All rates and sample data are synthetic.

pub mod json;
pub mod quote;
pub mod rates;
pub mod shipment;

use crate::json::{fmt_num, Json};
use crate::quote::{cents_to_text, crossover, decide, sweep_weight, Decision, Quote};
use crate::rates::Rates;
use crate::shipment::{validate_shipment_json, Shipment};

/// The default synthetic rate tables.
pub const DEFAULT_RATES: &str = include_str!("../rates.default.json");
/// The synthetic sample shipments used by the demo.
pub const SAMPLE_SHIPMENTS: &str = include_str!("../samples/shipments.json");

/// Read rate JSON text and build the typed tables. Errors are the check messages.
pub fn load_rates(text: &str) -> Result<Rates, Vec<String>> {
    let v = json::parse(text).map_err(|e| vec![e])?;
    Rates::from_json(&v)
}

/// Decide each shipment of a JSON list. Each result object carries the shipment name.
pub fn decide_report(shipments: &Json, rates: &Rates) -> Result<Json, String> {
    let items = match shipments {
        Json::Arr(items) => items,
        _ => return Err("shipments must be a JSON list".to_string()),
    };
    let mut out: Vec<Json> = Vec::new();
    for raw in items {
        let errs = validate_shipment_json(raw, rates);
        let decision = if errs.is_empty() {
            decide(&Shipment::from_json(raw), rates)
        } else {
            Decision::invalid(&errs)
        };
        let name = match raw.get("name") {
            Some(Json::Str(s)) => Some(s.clone()),
            _ => None,
        };
        out.push(decision.to_json(name));
    }
    Ok(Json::Arr(out))
}

/// Sweep the total weight of the named shipment and report the rows and the crossover.
pub fn sweep_report(shipments: &Json, rates: &Rates, name: &str, from_lb: f64, to_lb: f64, step_lb: f64) -> Result<Json, String> {
    let items = match shipments {
        Json::Arr(items) => items,
        _ => return Err("shipments must be a JSON list".to_string()),
    };
    let raw = items
        .iter()
        .find(|s| matches!(s.get("name"), Some(Json::Str(n)) if n.as_str() == name));
    let raw = match raw {
        Some(r) => r,
        None => return Err(format!("no shipment named {}", name)),
    };
    let rows = sweep_weight(&Shipment::from_json(raw), rates, from_lb, to_lb, step_lb);
    let cross = match crossover(&rows) {
        Some(r) => r.to_json(),
        None => Json::Null,
    };
    let row_json: Vec<Json> = rows.iter().map(|r| r.to_json()).collect();
    Ok(Json::Obj(vec![
        ("name".to_string(), Json::Str(name.to_string())),
        ("rows".to_string(), Json::Arr(row_json)),
        ("crossover".to_string(), cross),
    ]))
}

fn cell(label: &str, q: &Quote) -> String {
    if q.eligible {
        return format!("{} {}", label, cents_to_text(q.cents));
    }
    let codes: Vec<&str> = q.reasons.iter().map(|r| r.split(':').next().unwrap_or("")).collect();
    format!("{} n/a ({})", label, codes.join(","))
}

/// The demo text: one decision line per sample shipment, then the weight crossover of the last one.
pub fn demo_text() -> Result<String, String> {
    let rates = load_rates(DEFAULT_RATES).map_err(|e| e.join("; "))?;
    let list = json::parse(SAMPLE_SHIPMENTS)?;
    let ships: Vec<Shipment> = match &list {
        Json::Arr(items) => items.iter().map(Shipment::from_json).collect(),
        _ => return Err("sample shipments must be a JSON list".to_string()),
    };
    let names: Vec<String> = ships.iter().map(|s| s.name.clone().unwrap_or_default()).collect();
    let width = names.iter().map(|n| n.chars().count()).max().unwrap_or(0);

    let mut out = String::new();
    for (s, name) in ships.iter().zip(names.iter()) {
        let d = decide(s, &rates);
        let pad = " ".repeat(width - name.chars().count());
        out.push_str(&format!(
            "{}{}  {}  {}  -> {}\n",
            name,
            pad,
            cell("parcel", &d.parcel),
            cell("ltl", &d.ltl.quote),
            d.mode.as_str().to_uppercase()
        ));
    }

    let near = match ships.last() {
        Some(s) => s,
        None => return Ok(out),
    };
    match crossover(&sweep_weight(near, &rates, 100.0, 500.0, 1.0)) {
        Some(c) => out.push_str(&format!(
            "Crossover at {} lb: LTL {} cheaper than parcel {}\n",
            fmt_num(c.total_lb),
            cents_to_text(c.ltl_cents),
            cents_to_text(c.parcel_cents)
        )),
        None => out.push_str("No crossover between 100 and 500 lb\n"),
    }
    Ok(out)
}
