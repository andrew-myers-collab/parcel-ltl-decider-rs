//! Shipments: pieces with size and weight, a zone, and two delivery options.

use crate::json::Json;
use crate::rates::Rates;

/// One piece line. Parcel treats each unit as one box; LTL treats it as one handling unit.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub qty: f64,
    pub l: f64,
    pub w: f64,
    pub h: f64,
    pub weight: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shipment {
    pub name: Option<String>,
    pub pieces: Vec<Piece>,
    /// Zone key as text; None when the input has no zone.
    pub zone: Option<String>,
    pub residential: bool,
    pub liftgate: bool,
}

const PIECE_KEYS: [&str; 5] = ["qty", "l", "w", "h", "weight"];

impl Shipment {
    /// Build a shipment from JSON. Missing or bad numbers become NaN; check the JSON first.
    pub fn from_json(v: &Json) -> Shipment {
        let field = |p: &Json, k: &str| -> f64 {
            match p.get(k) {
                Some(Json::Num(x)) => *x,
                _ => f64::NAN,
            }
        };
        let pieces: Vec<Piece> = match v.get("pieces") {
            Some(Json::Arr(items)) => items
                .iter()
                .map(|p| Piece {
                    qty: field(p, "qty"),
                    l: field(p, "l"),
                    w: field(p, "w"),
                    h: field(p, "h"),
                    weight: field(p, "weight"),
                })
                .collect(),
            _ => Vec::new(),
        };
        let name = match v.get("name") {
            Some(Json::Str(s)) => Some(s.clone()),
            _ => None,
        };
        Shipment {
            name,
            pieces,
            zone: v.get("zone").map(|z| z.js_text()),
            residential: v.get("residential").map(|x| x.truthy()).unwrap_or(false),
            liftgate: v.get("liftgate").map(|x| x.truthy()).unwrap_or(false),
        }
    }

    /// Zone text for messages ("undefined" when missing, as in the original).
    pub fn zone_text(&self) -> String {
        match &self.zone {
            Some(z) => z.clone(),
            None => "undefined".to_string(),
        }
    }

    /// Sum of qty * weight, without rounding.
    pub fn total_weight(&self) -> f64 {
        let mut sum = 0.0_f64;
        for p in &self.pieces {
            sum += p.qty * p.weight;
        }
        sum
    }
}

fn check_zone(errs: &mut Vec<String>, zone: Option<String>, rates: &Rates) {
    let known = match &zone {
        Some(z) => rates.parcel.zone(z).is_some() && rates.ltl.cwt(z).is_some(),
        None => false,
    };
    if !known {
        let text = zone.unwrap_or_else(|| "undefined".to_string());
        errs.push(format!("zone {} is not in both zone tables", text));
    }
}

/// List every problem in a raw JSON shipment. An empty list means it can be priced.
pub fn validate_shipment_json(v: &Json, rates: &Rates) -> Vec<String> {
    if !v.is_object_like() {
        return vec!["Shipment is not an object".to_string()];
    }
    let mut errs: Vec<String> = Vec::new();
    match v.get("pieces") {
        Some(Json::Arr(items)) if !items.is_empty() => {
            for (i, p) in items.iter().enumerate() {
                for k in PIECE_KEYS {
                    let value = if p.truthy() { p.get(k) } else { None };
                    match value {
                        None => errs.push(format!("pieces[{}].{} is missing", i, k)),
                        Some(x) => match x.num() {
                            None => errs.push(format!("pieces[{}].{} is not a finite number", i, k)),
                            Some(n) => {
                                if n <= 0.0 {
                                    errs.push(format!("pieces[{}].{} must be above 0", i, k));
                                }
                            }
                        },
                    }
                }
                if let Some(q) = p.get("qty").and_then(|x| x.num()) {
                    if q.fract() != 0.0 {
                        errs.push(format!("pieces[{}].qty must be an integer", i));
                    }
                }
            }
        }
        _ => errs.push("pieces must be a non-empty list".to_string()),
    }
    check_zone(&mut errs, v.get("zone").map(|z| z.js_text()), rates);
    errs
}

/// The same check on a typed shipment (used by `decide` and by the weight sweep).
pub fn validate_shipment(s: &Shipment, rates: &Rates) -> Vec<String> {
    let mut errs: Vec<String> = Vec::new();
    if s.pieces.is_empty() {
        errs.push("pieces must be a non-empty list".to_string());
    }
    for (i, p) in s.pieces.iter().enumerate() {
        let values = [p.qty, p.l, p.w, p.h, p.weight];
        for (k, x) in PIECE_KEYS.iter().zip(values.iter()) {
            if !x.is_finite() {
                errs.push(format!("pieces[{}].{} is not a finite number", i, k));
            } else if *x <= 0.0 {
                errs.push(format!("pieces[{}].{} must be above 0", i, k));
            }
        }
        if p.qty.is_finite() && p.qty.fract() != 0.0 {
            errs.push(format!("pieces[{}].qty must be an integer", i));
        }
    }
    check_zone(&mut errs, s.zone.clone(), rates);
    errs
}
