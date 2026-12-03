//! Parcel and LTL quotes, the mode decision, and the weight sweep.
//! Money is integer cents (i64). Rate tables are in dollars.

use crate::json::{fmt_num, Json};
use crate::rates::{Rates, WeightBreak};
use crate::shipment::{validate_shipment, Piece, Shipment};

/// Dollars to cents, half up: floor(x * 100 + 0.5 + 1e-9).
pub fn round_cents(x: f64) -> i64 {
    (x * 100.0 + 0.5 + 1e-9).floor() as i64
}

/// A percentage of a cent amount, rounded half up to cents.
pub fn pct_cents(pct: f64, cents: i64) -> i64 {
    ((pct / 100.0) * cents as f64 + 0.5 + 1e-9).floor() as i64
}

/// Cents as "$12.34" (or "-$12.34").
pub fn cents_to_text(cents: i64) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let abs = cents.abs();
    format!("{}${}.{:02}", sign, abs / 100, abs % 100)
}

/// Dimensional weight: each side rounded up to a whole inch, volume divided by the divisor.
pub fn dim_weight(l: f64, w: f64, h: f64, divisor: f64) -> f64 {
    (l.ceil() * w.ceil() * h.ceil()) / divisor
}

#[derive(Clone, Debug, PartialEq)]
pub struct Billable {
    pub actual: f64,
    pub dim: f64,
    pub billable: f64,
    /// Sides rounded up, in input order (l, w, h).
    pub dims: [f64; 3],
}

pub fn billable_weight_lb(piece: &Piece, dim_divisor: f64) -> Billable {
    let dim = dim_weight(piece.l, piece.w, piece.h, dim_divisor);
    Billable {
        actual: piece.weight,
        dim,
        billable: piece.weight.max(dim).ceil(),
        dims: [piece.l.ceil(), piece.w.ceil(), piece.h.ceil()],
    }
}

/// Sides sorted a >= b >= c, with girth 2 * (b + c).
struct Girth {
    a: f64,
    b: f64,
    length_plus_girth: f64,
}

fn girth_of(dims: [f64; 3]) -> Girth {
    let mut s = dims;
    s.sort_by(|x, y| y.total_cmp(x));
    let girth = 2.0 * (s[1] + s[2]);
    Girth {
        a: s[0],
        b: s[1],
        length_plus_girth: s[0] + girth,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub code: String,
    pub label: String,
    pub cents: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Quote {
    pub eligible: bool,
    pub reasons: Vec<String>,
    pub cents: i64,
    pub lines: Vec<Line>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LtlQuote {
    pub quote: Quote,
    pub density: f64,
    pub freight_class: Option<String>,
}

impl Quote {
    fn empty() -> Quote {
        Quote {
            eligible: false,
            reasons: Vec::new(),
            cents: 0,
            lines: Vec::new(),
        }
    }

    fn not_eligible(reason: String) -> Quote {
        Quote {
            eligible: false,
            reasons: vec![reason],
            cents: 0,
            lines: Vec::new(),
        }
    }

    /// The line with this code, if any.
    pub fn line(&self, code: &str) -> Option<Line> {
        self.lines.iter().find(|l| l.code == code).cloned()
    }

    pub fn to_json(&self) -> Json {
        Json::Obj(self.json_pairs())
    }

    fn json_pairs(&self) -> Vec<(String, Json)> {
        let reasons: Vec<Json> = self.reasons.iter().map(|r| Json::Str(r.clone())).collect();
        let lines: Vec<Json> = self
            .lines
            .iter()
            .map(|l| {
                obj(vec![
                    ("code", Json::Str(l.code.clone())),
                    ("label", Json::Str(l.label.clone())),
                    ("cents", Json::Num(l.cents as f64)),
                ])
            })
            .collect();
        vec![
            ("eligible".to_string(), Json::Bool(self.eligible)),
            ("reasons".to_string(), Json::Arr(reasons)),
            ("cents".to_string(), Json::Num(self.cents as f64)),
            ("lines".to_string(), Json::Arr(lines)),
        ]
    }
}

impl LtlQuote {
    pub fn to_json(&self) -> Json {
        let mut pairs = self.quote.json_pairs();
        pairs.push(("density".to_string(), Json::Num(self.density)));
        let class = match &self.freight_class {
            Some(c) => Json::Str(c.clone()),
            None => Json::Null,
        };
        pairs.push(("freightClass".to_string(), class));
        Json::Obj(pairs)
    }
}

fn obj(pairs: Vec<(&str, Json)>) -> Json {
    Json::Obj(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

fn add_line(lines: &mut Vec<Line>, code: &str, label: &str, cents: i64) {
    if cents != 0 {
        lines.push(Line {
            code: code.to_string(),
            label: label.to_string(),
            cents,
        });
    }
}

/// Parcel price: each unit of a piece line is one box. Cost per box times qty.
pub fn parcel_quote(shipment: &Shipment, rates: &Rates) -> Quote {
    let p = &rates.parcel;
    let zone_key = shipment.zone_text();
    let zone = match p.zone(&zone_key) {
        Some(z) => z,
        None => {
            return Quote::not_eligible(format!(
                "ZONE_UNKNOWN: parcel zone {} is not in the rate table",
                zone_key
            ))
        }
    };
    let mut reasons: Vec<String> = Vec::new();
    let (mut over_weight, mut over_length, mut over_girth) = (false, false, false);
    let (mut base, mut resi, mut handling, mut large, mut fuel) = (0_i64, 0_i64, 0_i64, 0_i64, 0_i64);

    for piece in &shipment.pieces {
        let b = billable_weight_lb(piece, rates.dim_divisor);
        let g = girth_of(b.dims);
        if b.actual > p.max_weight_lb && !over_weight {
            over_weight = true;
            reasons.push(format!(
                "PARCEL_WEIGHT: box weight {} lb is over the {} lb limit",
                fmt_num(b.actual),
                fmt_num(p.max_weight_lb)
            ));
        }
        if g.a > p.max_length_in && !over_length {
            over_length = true;
            reasons.push(format!(
                "PARCEL_LENGTH: longest side {} in is over the {} in limit",
                fmt_num(g.a),
                fmt_num(p.max_length_in)
            ));
        }
        if g.length_plus_girth > p.max_length_plus_girth_in && !over_girth {
            over_girth = true;
            reasons.push(format!(
                "PARCEL_GIRTH: length plus girth {} in is over the {} in limit",
                fmt_num(g.length_plus_girth),
                fmt_num(p.max_length_plus_girth_in)
            ));
        }

        let is_large = g.length_plus_girth > 130.0;
        let billable = if is_large {
            b.billable.max(p.large_package_min_billable_lb)
        } else {
            b.billable
        };
        let is_handling = !is_large && (g.a > 48.0 || g.b > 30.0 || b.actual > 50.0);

        let rate = round_cents((zone.base + zone.per_lb * billable) * (1.0 - p.discount_pct / 100.0));
        let s_resi = if shipment.residential { round_cents(p.residential) } else { 0 };
        let s_hand = if is_handling { round_cents(p.additional_handling) } else { 0 };
        let s_large = if is_large { round_cents(p.large_package) } else { 0 };
        let f = pct_cents(p.fuel_pct, rate + s_resi + s_hand + s_large);

        let qty = piece.qty as i64;
        base += qty * rate;
        resi += qty * s_resi;
        handling += qty * s_hand;
        large += qty * s_large;
        fuel += qty * f;
    }

    let mut lines: Vec<Line> = Vec::new();
    add_line(&mut lines, "BASE_RATE", "Zone rate on billable weight", base);
    add_line(&mut lines, "RESIDENTIAL", "Residential surcharge", resi);
    add_line(&mut lines, "ADDITIONAL_HANDLING", "Additional handling", handling);
    add_line(&mut lines, "LARGE_PACKAGE", "Large package", large);
    add_line(&mut lines, "FUEL", "Fuel surcharge", fuel);
    let eligible = reasons.is_empty();
    Quote {
        eligible,
        reasons,
        cents: base + resi + handling + large + fuel,
        lines,
    }
}

/// LTL price: density sets the class, the weight break sets the factor.
pub fn ltl_quote(shipment: &Shipment, rates: &Rates) -> LtlQuote {
    let t = &rates.ltl;
    let mut total_lb = 0.0_f64;
    let mut cube_in = 0.0_f64;
    for piece in &shipment.pieces {
        total_lb += piece.qty * piece.weight;
        cube_in += piece.qty * piece.l * piece.w * piece.h;
    }
    // Remove float noise from the sweep scaling.
    total_lb = (total_lb * 1e6).round() / 1e6;
    let cube_ft = cube_in / 1728.0;
    let density = total_lb / cube_ft;

    let mut classes = t.density_classes.clone();
    classes.sort_by(|x, y| y.min_pcf.total_cmp(&x.min_pcf));
    let freight_class: Option<String> = classes
        .iter()
        .find(|r| density >= r.min_pcf)
        .map(|r| r.class.clone());

    let zone_key = shipment.zone_text();
    let (cwt, class) = match (t.cwt(&zone_key), freight_class.clone()) {
        (Some(c), Some(k)) => (c, k),
        _ => {
            return LtlQuote {
                quote: Quote::not_eligible(format!(
                    "ZONE_UNKNOWN: LTL zone {} or class is not in the rate table",
                    zone_key
                )),
                density,
                freight_class,
            }
        }
    };

    let mut reasons: Vec<String> = Vec::new();
    if total_lb < t.min_weight_lb {
        reasons.push(format!(
            "LTL_MIN_WEIGHT: total weight {} lb is under the {} lb minimum",
            fmt_num(total_lb),
            fmt_num(t.min_weight_lb)
        ));
    }

    let class_factor = t.factor_for_class(&class).unwrap_or(f64::NAN);
    let disc = 1.0 - t.discount_pct / 100.0;
    let charge_at = |w: f64, factor: f64| -> f64 { (w / 100.0) * cwt * class_factor * factor * disc };

    // Break factor: the row with the largest min_lb at or under the total weight.
    let mut brk: WeightBreak = t.weight_breaks[0];
    for b in &t.weight_breaks {
        if b.min_lb <= total_lb && b.min_lb >= brk.min_lb {
            brk = *b;
        }
    }
    // Next break: the lowest min_lb above the total weight.
    let mut next: Option<WeightBreak> = None;
    for b in &t.weight_breaks {
        if b.min_lb > total_lb {
            let lower = match next {
                None => true,
                Some(n) => b.min_lb < n.min_lb,
            };
            if lower {
                next = Some(*b);
            }
        }
    }

    let mut charge = round_cents(charge_at(total_lb, brk.factor));
    let mut used_break = false;
    let mut next_lb = 0.0_f64;
    if let Some(n) = next {
        let alt = round_cents(charge_at(n.min_lb, n.factor));
        if alt < charge {
            charge = alt;
            used_break = true;
            next_lb = n.min_lb;
        }
    }
    let min_c = round_cents(t.min_charge);
    let min_applied = min_c > charge;
    let linehaul = if min_applied { min_c } else { charge };

    let mut lines: Vec<Line> = Vec::new();
    if used_break && !min_applied {
        let label = format!("Linehaul priced at the {} lb break", fmt_num(next_lb));
        add_line(&mut lines, "WEIGHT_BREAK", &label, linehaul);
    } else if min_applied {
        add_line(&mut lines, "MIN_CHARGE", "Minimum charge applies", linehaul);
    } else {
        let label = format!("Linehaul, class {}, break factor {}", class, fmt_num(brk.factor));
        add_line(&mut lines, "LINEHAUL", &label, linehaul);
    }

    let mut acc = 0_i64;
    if shipment.liftgate {
        let v = round_cents(t.liftgate);
        acc += v;
        add_line(&mut lines, "LIFTGATE", "Liftgate", v);
    }
    if shipment.residential {
        let v = round_cents(t.residential);
        acc += v;
        add_line(&mut lines, "RESIDENTIAL", "Residential delivery", v);
    }
    let fuel = pct_cents(t.fuel_pct, linehaul + acc);
    add_line(&mut lines, "FUEL", "Fuel surcharge", fuel);

    let eligible = reasons.is_empty();
    LtlQuote {
        quote: Quote {
            eligible,
            reasons,
            cents: linehaul + acc + fuel,
            lines,
        },
        density,
        freight_class: Some(class),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Parcel,
    Ltl,
    Neither,
}

impl Mode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Mode::Parcel => "parcel",
            Mode::Ltl => "ltl",
            Mode::Neither => "none",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Decision {
    pub mode: Mode,
    pub parcel: Quote,
    pub ltl: LtlQuote,
    pub savings_cents: i64,
    pub reason: String,
}

impl Decision {
    /// The result for a shipment that fails the input check.
    pub fn invalid(errs: &[String]) -> Decision {
        Decision {
            mode: Mode::Neither,
            parcel: Quote::empty(),
            ltl: LtlQuote {
                quote: Quote::empty(),
                density: 0.0,
                freight_class: None,
            },
            savings_cents: 0,
            reason: format!("INVALID_SHIPMENT: {}", errs.join("; ")),
        }
    }

    /// The JSON report object. `name` comes first when given.
    pub fn to_json(&self, name: Option<String>) -> Json {
        let mut pairs: Vec<(String, Json)> = Vec::new();
        if let Some(n) = name {
            pairs.push(("name".to_string(), Json::Str(n)));
        }
        pairs.push(("mode".to_string(), Json::Str(self.mode.as_str().to_string())));
        pairs.push(("parcel".to_string(), self.parcel.to_json()));
        pairs.push(("ltl".to_string(), self.ltl.to_json()));
        pairs.push(("savingsCents".to_string(), Json::Num(self.savings_cents as f64)));
        pairs.push(("reason".to_string(), Json::Str(self.reason.clone())));
        Json::Obj(pairs)
    }
}

/// Price both modes and pick the cheaper eligible one. A tie picks parcel.
pub fn decide(shipment: &Shipment, rates: &Rates) -> Decision {
    let bad = validate_shipment(shipment, rates);
    if !bad.is_empty() {
        return Decision::invalid(&bad);
    }
    let parcel = parcel_quote(shipment, rates);
    let ltl = ltl_quote(shipment, rates);
    let p_ok = parcel.eligible;
    let l_ok = ltl.quote.eligible;
    let (mode, savings_cents, reason) = if p_ok && l_ok {
        if ltl.quote.cents < parcel.cents {
            let saved = parcel.cents - ltl.quote.cents;
            (Mode::Ltl, saved, format!("LTL is cheaper by {}", cents_to_text(saved)))
        } else {
            let saved = ltl.quote.cents - parcel.cents;
            let text = if saved == 0 {
                "Tie: parcel chosen".to_string()
            } else {
                format!("Parcel is cheaper by {}", cents_to_text(saved))
            };
            (Mode::Parcel, saved, text)
        }
    } else if p_ok {
        (Mode::Parcel, 0, format!("Only parcel is eligible. {}", ltl.quote.reasons.join("; ")))
    } else if l_ok {
        (Mode::Ltl, 0, format!("Only LTL is eligible. {}", parcel.reasons.join("; ")))
    } else {
        let mut all: Vec<String> = parcel.reasons.clone();
        all.extend(ltl.quote.reasons.iter().cloned());
        (Mode::Neither, 0, format!("No mode is eligible. {}", all.join("; ")))
    };
    Decision {
        mode,
        parcel,
        ltl,
        savings_cents,
        reason,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SweepRow {
    pub total_lb: f64,
    pub mode: Mode,
    pub parcel_cents: i64,
    pub ltl_cents: i64,
}

impl SweepRow {
    pub fn to_json(&self) -> Json {
        obj(vec![
            ("totalLb", Json::Num(self.total_lb)),
            ("mode", Json::Str(self.mode.as_str().to_string())),
            ("parcelCents", Json::Num(self.parcel_cents as f64)),
            ("ltlCents", Json::Num(self.ltl_cents as f64)),
        ])
    }
}

/// Scale every piece weight so the total is t, for t = from, from + step, ... up to `to`.
/// Size and count stay fixed. A step of 0 or less gives no rows.
pub fn sweep_weight(shipment: &Shipment, rates: &Rates, from_lb: f64, to_lb: f64, step_lb: f64) -> Vec<SweepRow> {
    let mut rows: Vec<SweepRow> = Vec::new();
    if step_lb.is_nan() || step_lb <= 0.0 {
        return rows;
    }
    let base = shipment.total_weight();
    let mut i: u64 = 0;
    loop {
        let t = from_lb + (i as f64) * step_lb;
        if t > to_lb + 1e-9 {
            break;
        }
        let mut scaled = shipment.clone();
        for p in scaled.pieces.iter_mut() {
            p.weight = (p.weight * t) / base;
        }
        let d = decide(&scaled, rates);
        rows.push(SweepRow {
            total_lb: t,
            mode: d.mode,
            parcel_cents: d.parcel.cents,
            ltl_cents: d.ltl.quote.cents,
        });
        i += 1;
    }
    rows
}

/// The first sweep row where LTL wins, if any.
pub fn crossover(rows: &[SweepRow]) -> Option<SweepRow> {
    rows.iter().find(|r| r.mode == Mode::Ltl).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn girth_sorts_sides() {
        let g = girth_of([10.0, 48.0, 20.0]);
        assert_eq!(g.a, 48.0);
        assert_eq!(g.b, 20.0);
        assert_eq!(g.length_plus_girth, 48.0 + 2.0 * (20.0 + 10.0));
    }

    #[test]
    fn pct_cents_rounds_half_up() {
        assert_eq!(pct_cents(14.0, 2402), 336); // 336.28
        assert_eq!(pct_cents(50.0, 1), 1); // 0.5 rounds up
        assert_eq!(pct_cents(0.0, 999), 0);
    }
}
