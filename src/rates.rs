//! Rate tables: the check of the raw JSON and the typed tables that the quotes use.
//! All rates are synthetic. Money in the tables is in dollars.

use crate::json::Json;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zone {
    pub base: f64,
    pub per_lb: f64,
}

#[derive(Clone, Debug)]
pub struct ParcelRates {
    pub max_weight_lb: f64,
    pub max_length_in: f64,
    pub max_length_plus_girth_in: f64,
    pub large_package_min_billable_lb: f64,
    pub discount_pct: f64,
    pub zones: Vec<(String, Zone)>,
    pub residential: f64,
    pub additional_handling: f64,
    pub large_package: f64,
    pub fuel_pct: f64,
}

#[derive(Clone, Debug)]
pub struct DensityClass {
    pub min_pcf: f64,
    pub class: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeightBreak {
    pub min_lb: f64,
    pub factor: f64,
}

#[derive(Clone, Debug)]
pub struct LtlRates {
    pub min_weight_lb: f64,
    pub min_charge: f64,
    pub discount_pct: f64,
    pub zone_cwt: Vec<(String, f64)>,
    pub class_factor: Vec<(String, f64)>,
    pub density_classes: Vec<DensityClass>,
    pub weight_breaks: Vec<WeightBreak>,
    pub liftgate: f64,
    pub residential: f64,
    pub fuel_pct: f64,
}

#[derive(Clone, Debug)]
pub struct Rates {
    pub dim_divisor: f64,
    pub parcel: ParcelRates,
    pub ltl: LtlRates,
}

impl ParcelRates {
    pub fn zone(&self, key: &str) -> Option<Zone> {
        self.zones.iter().find(|(k, _)| k.as_str() == key).map(|(_, z)| *z)
    }
}

impl LtlRates {
    pub fn cwt(&self, key: &str) -> Option<f64> {
        lookup(&self.zone_cwt, key)
    }

    pub fn factor_for_class(&self, key: &str) -> Option<f64> {
        lookup(&self.class_factor, key)
    }
}

fn lookup(table: &[(String, f64)], key: &str) -> Option<f64> {
    table.iter().find(|(k, _)| k.as_str() == key).map(|(_, v)| *v)
}

/// Number at `obj.key`, or NaN. Only used after the check has passed.
fn num_at(obj: Option<&Json>, key: &str) -> f64 {
    obj.and_then(|o| o.get(key)).and_then(|v| v.num()).unwrap_or(f64::NAN)
}

fn number_table(obj: Option<&Json>) -> Vec<(String, f64)> {
    let mut out: Vec<(String, f64)> = Vec::new();
    if let Some(o) = obj {
        for k in o.keys() {
            let v = num_at(Some(o), &k);
            out.push((k, v));
        }
    }
    out
}

impl Rates {
    /// Check the raw rate JSON, then build the typed tables.
    pub fn from_json(v: &Json) -> Result<Rates, Vec<String>> {
        let errs = validate_rates(v);
        if !errs.is_empty() {
            return Err(errs);
        }
        let p = v.get("parcel");
        let s = p.and_then(|x| x.get("surcharges"));
        let mut zones: Vec<(String, Zone)> = Vec::new();
        if let Some(zj) = p.and_then(|x| x.get("zones")) {
            for k in zj.keys() {
                let row = zj.get(&k);
                let zone = Zone {
                    base: num_at(row, "base"),
                    per_lb: num_at(row, "per_lb"),
                };
                zones.push((k, zone));
            }
        }
        let parcel = ParcelRates {
            max_weight_lb: num_at(p, "max_weight_lb"),
            max_length_in: num_at(p, "max_length_in"),
            max_length_plus_girth_in: num_at(p, "max_length_plus_girth_in"),
            large_package_min_billable_lb: num_at(p, "large_package_min_billable_lb"),
            discount_pct: num_at(p, "discount_pct"),
            zones,
            residential: num_at(s, "residential"),
            additional_handling: num_at(s, "additional_handling"),
            large_package: num_at(s, "large_package"),
            fuel_pct: num_at(s, "fuel_pct"),
        };

        let t = v.get("ltl");
        let a = t.and_then(|x| x.get("accessorials"));
        let mut density_classes: Vec<DensityClass> = Vec::new();
        if let Some(Json::Arr(rows)) = t.and_then(|x| x.get("density_classes")) {
            for r in rows {
                let class = match r.get("class") {
                    Some(c) => c.js_text(),
                    None => String::new(),
                };
                density_classes.push(DensityClass {
                    min_pcf: num_at(Some(r), "min_pcf"),
                    class,
                });
            }
        }
        let mut weight_breaks: Vec<WeightBreak> = Vec::new();
        if let Some(Json::Arr(rows)) = t.and_then(|x| x.get("weight_breaks")) {
            for r in rows {
                weight_breaks.push(WeightBreak {
                    min_lb: num_at(Some(r), "min_lb"),
                    factor: num_at(Some(r), "factor"),
                });
            }
        }
        let ltl = LtlRates {
            min_weight_lb: num_at(t, "min_weight_lb"),
            min_charge: num_at(t, "min_charge"),
            discount_pct: num_at(t, "discount_pct"),
            zone_cwt: number_table(t.and_then(|x| x.get("zone_cwt"))),
            class_factor: number_table(t.and_then(|x| x.get("class_factor"))),
            density_classes,
            weight_breaks,
            liftgate: num_at(a, "liftgate"),
            residential: num_at(a, "residential"),
            fuel_pct: num_at(a, "fuel_pct"),
        };

        Ok(Rates {
            dim_divisor: num_at(Some(v), "dim_divisor"),
            parcel,
            ltl,
        })
    }
}

const PARCEL_KEYS: &[&str] = &[
    "max_weight_lb",
    "max_length_in",
    "max_length_plus_girth_in",
    "large_package_min_billable_lb",
    "discount_pct",
];
const ZONE_KEYS: &[&str] = &["base", "per_lb"];
const SURCHARGE_KEYS: &[&str] = &["residential", "additional_handling", "large_package", "fuel_pct"];
const LTL_KEYS: &[&str] = &["min_weight_lb", "min_charge", "discount_pct"];
const ACCESSORIAL_KEYS: &[&str] = &["liftgate", "residential", "fuel_pct"];

/// Check that `obj` is an object and that each key holds a finite number.
/// Returns false when `obj` itself is missing.
fn need(errs: &mut Vec<String>, obj: Option<&Json>, path: &str, keys: &[&str]) -> bool {
    let obj = match obj {
        Some(o) if o.is_object_like() => o,
        _ => {
            errs.push(format!("Missing {}", path));
            return false;
        }
    };
    for &k in keys {
        match obj.get(k) {
            None => errs.push(format!("Missing {}.{}", path, k)),
            Some(v) => {
                if v.num().is_none() {
                    errs.push(format!("{}.{} is not a finite number", path, k));
                }
            }
        }
    }
    true
}

/// Check each row of a keyed table. With `keys`, each row is an object; without, each row is a number.
fn table(errs: &mut Vec<String>, obj: Option<&Json>, path: &str, keys: Option<&[&str]>) {
    let obj = match obj {
        Some(o) if o.is_object_like() => o,
        _ => {
            errs.push(format!("Missing {}", path));
            return;
        }
    };
    for z in obj.keys() {
        let row = obj.get(&z);
        let row_path = format!("{}.{}", path, z);
        match keys {
            Some(ks) => {
                need(errs, row, &row_path, ks);
            }
            None => {
                if row.and_then(|r| r.num()).is_none() {
                    errs.push(format!("{} is not a finite number", row_path));
                }
            }
        }
    }
}

fn check_pct(errs: &mut Vec<String>, obj: &Json, path: &str) {
    if let Some(d) = obj.get("discount_pct").and_then(|v| v.num()) {
        if !(0.0..=100.0).contains(&d) {
            errs.push(format!("{}.discount_pct must be 0 to 100", path));
        }
    }
}

fn check_density_classes(errs: &mut Vec<String>, t: &Json) {
    let rows = match t.get("density_classes") {
        Some(Json::Arr(rows)) if !rows.is_empty() => rows,
        _ => {
            errs.push("Missing ltl.density_classes".to_string());
            return;
        }
    };
    let factors = t.get("class_factor");
    for (i, r) in rows.iter().enumerate() {
        let path = format!("ltl.density_classes[{}]", i);
        need(errs, Some(r), &path, &["min_pcf"]);
        let class = if r.truthy() { r.get("class") } else { None };
        match class {
            None => errs.push(format!("Missing {}.class", path)),
            Some(c) => {
                let text = c.js_text();
                let known = match factors {
                    Some(f) if f.truthy() => f.get(&text).is_some(),
                    _ => false,
                };
                if !known {
                    errs.push(format!("{}.class {} is not in class_factor", path, text));
                }
            }
        }
    }
}

fn break_min(r: &Json) -> Option<f64> {
    match r.get("min_lb") {
        Some(Json::Num(x)) => Some(*x),
        _ => None,
    }
}

fn check_weight_breaks(errs: &mut Vec<String>, t: &Json) {
    let rows = match t.get("weight_breaks") {
        Some(Json::Arr(rows)) if !rows.is_empty() => rows,
        _ => {
            errs.push("Missing ltl.weight_breaks".to_string());
            return;
        }
    };
    for (i, r) in rows.iter().enumerate() {
        need(errs, Some(r), &format!("ltl.weight_breaks[{}]", i), &["min_lb", "factor"]);
    }
    if rows[0].truthy() && break_min(&rows[0]) != Some(0.0) {
        errs.push("ltl.weight_breaks must start at min_lb 0".to_string());
    }
    for i in 1..rows.len() {
        let ascending = match (break_min(&rows[i]), break_min(&rows[i - 1])) {
            (Some(a), Some(b)) => a > b,
            _ => false,
        };
        if !ascending {
            errs.push("ltl.weight_breaks must be ascending by min_lb".to_string());
        }
    }
}

/// List every problem in the raw rate JSON. An empty list means the rates are usable.
pub fn validate_rates(rates: &Json) -> Vec<String> {
    if !rates.is_object_like() {
        return vec!["Rates is not an object".to_string()];
    }
    let mut errs: Vec<String> = Vec::new();
    match rates.get("dim_divisor") {
        None => errs.push("Missing dim_divisor".to_string()),
        Some(v) => match v.num() {
            None => errs.push("dim_divisor is not a finite number".to_string()),
            Some(d) => {
                if d <= 0.0 {
                    errs.push("dim_divisor must be above 0".to_string());
                }
            }
        },
    }

    let p = rates.get("parcel");
    if need(&mut errs, p, "parcel", PARCEL_KEYS) {
        if let Some(p) = p {
            table(&mut errs, p.get("zones"), "parcel.zones", Some(ZONE_KEYS));
            need(&mut errs, p.get("surcharges"), "parcel.surcharges", SURCHARGE_KEYS);
            check_pct(&mut errs, p, "parcel");
        }
    }

    let t = rates.get("ltl");
    if need(&mut errs, t, "ltl", LTL_KEYS) {
        if let Some(t) = t {
            table(&mut errs, t.get("zone_cwt"), "ltl.zone_cwt", None);
            table(&mut errs, t.get("class_factor"), "ltl.class_factor", None);
            need(&mut errs, t.get("accessorials"), "ltl.accessorials", ACCESSORIAL_KEYS);
            check_pct(&mut errs, t, "ltl");
            check_density_classes(&mut errs, t);
            check_weight_breaks(&mut errs, t);
        }
    }
    errs
}
