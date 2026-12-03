// Rule tests with the default synthetic rates.

use parcel_ltl_decider_rs::json::parse;
use parcel_ltl_decider_rs::quote::{
    billable_weight_lb, cents_to_text, crossover, decide, dim_weight, ltl_quote, parcel_quote, round_cents, sweep_weight, Mode,
};
use parcel_ltl_decider_rs::rates::{validate_rates, Rates};
use parcel_ltl_decider_rs::shipment::{validate_shipment_json, Piece, Shipment};
use parcel_ltl_decider_rs::{load_rates, DEFAULT_RATES, SAMPLE_SHIPMENTS};

fn rates() -> Rates {
    load_rates(DEFAULT_RATES).unwrap()
}

fn piece(qty: f64, l: f64, w: f64, h: f64, weight: f64) -> Piece {
    Piece { qty, l, w, h, weight }
}

fn ship(pieces: Vec<Piece>) -> Shipment {
    Shipment {
        name: None,
        pieces,
        zone: Some("4".to_string()),
        residential: false,
        liftgate: false,
    }
}

fn one_box(l: f64, w: f64, h: f64, weight: f64) -> Shipment {
    ship(vec![piece(1.0, l, w, h, weight)])
}

fn pallets(weight: f64) -> Shipment {
    ship(vec![piece(2.0, 48.0, 40.0, 48.0, weight)])
}

fn samples() -> Vec<Shipment> {
    match parse(SAMPLE_SHIPMENTS).unwrap() {
        parcel_ltl_decider_rs::json::Json::Arr(items) => items.iter().map(Shipment::from_json).collect(),
        _ => panic!("samples must be a list"),
    }
}

fn codes(lines: &[parcel_ltl_decider_rs::quote::Line]) -> Vec<String> {
    lines.iter().map(|l| l.code.clone()).collect()
}

fn has_code(lines: &[parcel_ltl_decider_rs::quote::Line], code: &str) -> bool {
    codes(lines).iter().any(|c| c.as_str() == code)
}

// Dimensional weight

#[test]
fn dim_rounds_each_dimension_up() {
    assert_eq!(dim_weight(12.2, 8.0, 6.0, 139.0), (13.0 * 8.0 * 6.0) / 139.0);
    let b = billable_weight_lb(&piece(1.0, 12.2, 7.1, 6.0, 1.0), 139.0);
    assert_eq!(b.dims, [13.0, 8.0, 6.0]);
}

#[test]
fn dim_golden_20x14x10() {
    let b = billable_weight_lb(&piece(1.0, 20.0, 14.0, 10.0, 12.0), rates().dim_divisor);
    assert_eq!(format!("{:.4}", b.dim), "20.1439");
    assert_eq!(b.billable, 21.0);
}

#[test]
fn dim_golden_fractional() {
    let b = billable_weight_lb(&piece(1.0, 12.2, 8.0, 6.0, 3.2), rates().dim_divisor);
    assert_eq!(format!("{:.4}", b.dim), "4.4892");
    assert_eq!(b.billable, 5.0);
}

#[test]
fn billable_uses_actual_when_heavier_and_rounds_up() {
    let r = rates();
    let b = billable_weight_lb(&piece(1.0, 10.0, 10.0, 10.0, 60.0), r.dim_divisor);
    assert_eq!(b.billable, 60.0);
    assert_eq!(b.actual, 60.0);
    assert_eq!(billable_weight_lb(&piece(1.0, 10.0, 10.0, 10.0, 10.2), r.dim_divisor).billable, 11.0);
}

#[test]
fn divisor_change() {
    let mut r = rates();
    r.dim_divisor = 166.0;
    // 2800 / 166 = 16.87
    assert_eq!(billable_weight_lb(&piece(1.0, 20.0, 14.0, 10.0, 12.0), r.dim_divisor).billable, 17.0);
}

// Parcel

#[test]
fn parcel_golden_total() {
    let q = parcel_quote(&one_box(20.0, 14.0, 10.0, 12.0), &rates());
    assert!(q.eligible);
    assert_eq!(q.cents, 2738);
    assert_eq!(cents_to_text(q.cents), "$27.38");
    assert_eq!(q.line("BASE_RATE").unwrap().cents, 2402);
    assert_eq!(q.line("FUEL").unwrap().cents, 336);
}

#[test]
fn parcel_residential_surcharge() {
    let mut s = one_box(20.0, 14.0, 10.0, 12.0);
    s.residential = true;
    assert_eq!(parcel_quote(&s, &rates()).cents, 3251); // 2402 + 450 = 2852; fuel 399
}

#[test]
fn parcel_additional_handling_triggers() {
    let r = rates();
    let by_length = parcel_quote(&one_box(49.0, 10.0, 10.0, 5.0), &r);
    assert!(has_code(&by_length.lines, "ADDITIONAL_HANDLING"));
    assert_eq!(by_length.cents, 5850);
    let by_second_side = parcel_quote(&one_box(40.0, 31.0, 8.0, 5.0), &r);
    assert!(has_code(&by_second_side.lines, "ADDITIONAL_HANDLING"));
    assert_eq!(by_second_side.cents, 8395);
    let by_weight = parcel_quote(&one_box(10.0, 10.0, 10.0, 60.0), &r);
    assert!(has_code(&by_weight.lines, "ADDITIONAL_HANDLING"));
    assert_eq!(by_weight.cents, 7547);
}

#[test]
fn parcel_large_package_min_billable_and_no_handling() {
    // Length plus girth 140; dim weight 72 lb is raised to 90.
    let q = parcel_quote(&one_box(100.0, 10.0, 10.0, 20.0), &rates());
    assert!(has_code(&q.lines, "LARGE_PACKAGE"));
    assert!(!has_code(&q.lines, "ADDITIONAL_HANDLING"));
    assert_eq!(q.line("BASE_RATE").unwrap().cents, 6680);
    assert_eq!(q.cents, 18445);
}

#[test]
fn parcel_over_weight_ineligible() {
    let q = parcel_quote(&one_box(20.0, 20.0, 20.0, 151.0), &rates());
    assert!(!q.eligible);
    assert!(q.reasons.iter().any(|r| r.starts_with("PARCEL_WEIGHT")));
}

#[test]
fn parcel_over_length_ineligible() {
    let q = parcel_quote(&one_box(109.0, 5.0, 5.0, 10.0), &rates());
    assert!(!q.eligible);
    assert_eq!(q.reasons, vec!["PARCEL_LENGTH: longest side 109 in is over the 108 in limit".to_string()]);
}

#[test]
fn parcel_over_girth_ineligible() {
    let q = parcel_quote(&one_box(100.0, 30.0, 30.0, 10.0), &rates());
    assert!(!q.eligible);
    assert!(q.reasons.iter().any(|r| r.starts_with("PARCEL_GIRTH")));
    assert!(!q.reasons.iter().any(|r| r.starts_with("PARCEL_LENGTH")));
}

#[test]
fn parcel_qty_multiplies() {
    let s = ship(vec![piece(3.0, 20.0, 14.0, 10.0, 12.0)]);
    assert_eq!(parcel_quote(&s, &rates()).cents, 3 * 2738);
}

#[test]
fn parcel_discount() {
    let mut r = rates();
    r.parcel.discount_pct = 10.0;
    assert_eq!(parcel_quote(&one_box(20.0, 14.0, 10.0, 12.0), &r).cents, 2465); // rate 2162, fuel 303
}

// LTL

#[test]
fn ltl_density_and_class() {
    let q = ltl_quote(&pallets(500.0), &rates());
    assert_eq!(format!("{:.3}", q.density), "9.375");
    assert_eq!(q.freight_class, Some("100".to_string()));
}

#[test]
fn ltl_class_boundary_inclusive() {
    let q = ltl_quote(&one_box(12.0, 12.0, 12.0, 9.0), &rates());
    assert_eq!(q.density, 9.0);
    assert_eq!(q.freight_class, Some("100".to_string()));
}

#[test]
fn ltl_min_weight_ineligible() {
    let q = ltl_quote(&one_box(20.0, 14.0, 10.0, 99.0), &rates());
    assert!(!q.quote.eligible);
    assert!(q.quote.reasons[0].starts_with("LTL_MIN_WEIGHT"));
}

#[test]
fn ltl_break_factor_selected() {
    let r = rates();
    assert!(ltl_quote(&pallets(250.0), &r).quote.lines[0].label.contains("break factor 0.85")); // 500 lb
    assert!(ltl_quote(&pallets(500.0), &r).quote.lines[0].label.contains("break factor 0.72")); // 1000 lb
}

#[test]
fn ltl_weight_break_check_uses_next_break() {
    // Density 10, class 100; priced as 2000 lb, not 16416 cents at 1900 lb.
    let q = ltl_quote(&one_box(72.0, 60.0, 76.0, 1900.0), &rates());
    assert!(has_code(&q.quote.lines, "WEIGHT_BREAK"));
    assert_eq!(q.quote.lines[0].label, "Linehaul priced at the 2000 lb break");
    assert_eq!(q.quote.lines[0].cents, 14400);
    assert_eq!(q.quote.cents, 17568);
}

#[test]
fn ltl_min_charge_applies() {
    let q = ltl_quote(&one_box(48.0, 40.0, 48.0, 100.0), &rates());
    assert!(has_code(&q.quote.lines, "MIN_CHARGE"));
    assert_eq!(q.quote.cents, 7320);
}

#[test]
fn ltl_accessorials() {
    let mut s = pallets(500.0);
    s.liftgate = true;
    s.residential = true;
    let q = ltl_quote(&s, &rates());
    assert!(has_code(&q.quote.lines, "LIFTGATE") && has_code(&q.quote.lines, "RESIDENTIAL"));
    assert_eq!(q.quote.cents, 28841); // 8640 + 6500 + 8500 = 23640; fuel 5201
}

#[test]
fn ltl_golden_total() {
    let q = ltl_quote(&pallets(500.0), &rates());
    assert!(q.quote.eligible);
    assert_eq!(q.quote.lines[0].cents, 8640);
    assert_eq!(q.quote.line("FUEL").unwrap().cents, 1901);
    assert_eq!(q.quote.cents, 10541);
    assert_eq!(cents_to_text(q.quote.cents), "$105.41");
}

// Decision

#[test]
fn decide_picks_cheaper() {
    let r = rates();
    let near = samples()[5].clone();
    assert_eq!(decide(&near, &r).mode, Mode::Ltl);
    let mut low = near.clone();
    low.pieces[0].weight = 40.0; // 200 lb
    let d = decide(&low, &r);
    assert_eq!(d.mode, Mode::Parcel);
    assert_eq!(d.savings_cents, d.ltl.quote.cents - d.parcel.cents);
}

#[test]
fn decide_tie_picks_parcel() {
    let mut r = rates();
    r.ltl.min_weight_lb = 1.0;
    r.ltl.min_charge = 27.38;
    r.ltl.fuel_pct = 0.0;
    let d = decide(&one_box(20.0, 14.0, 10.0, 12.0), &r);
    assert_eq!(d.parcel.cents, d.ltl.quote.cents);
    assert_eq!(d.mode, Mode::Parcel);
    assert_eq!(d.savings_cents, 0);
    assert_eq!(d.reason, "Tie: parcel chosen");
}

#[test]
fn decide_only_ltl_when_parcel_ineligible() {
    let d = decide(&pallets(500.0), &rates());
    assert_eq!(d.mode, Mode::Ltl);
    assert!(d.reason.contains("PARCEL_WEIGHT"));
}

#[test]
fn decide_none() {
    let d = decide(&one_box(110.0, 10.0, 10.0, 40.0), &rates());
    assert_eq!(d.mode, Mode::Neither);
    assert!(d.reason.contains("PARCEL_LENGTH"));
    assert!(d.reason.contains("LTL_MIN_WEIGHT"));
}

#[test]
fn decide_invalid_shipment() {
    let mut s = one_box(10.0, 10.0, 10.0, 5.0);
    s.pieces[0].weight = 0.0;
    let d = decide(&s, &rates());
    assert_eq!(d.mode, Mode::Neither);
    assert_eq!(d.reason, "INVALID_SHIPMENT: pieces[0].weight must be above 0");
    assert_eq!(d.ltl.freight_class, None);
}

// Sweep

#[test]
fn sweep_rows_and_step() {
    let rows = sweep_weight(&samples()[5], &rates(), 100.0, 500.0, 100.0);
    let totals: Vec<f64> = rows.iter().map(|r| r.total_lb).collect();
    assert_eq!(totals, vec![100.0, 200.0, 300.0, 400.0, 500.0]);
    assert!(sweep_weight(&samples()[5], &rates(), 100.0, 500.0, 0.0).is_empty());
}

#[test]
fn crossover_found() {
    let rows = sweep_weight(&samples()[5], &rates(), 100.0, 500.0, 1.0);
    let c = crossover(&rows).unwrap();
    assert_eq!(c.total_lb, 251.0);
    assert_eq!(c.mode, Mode::Ltl);
    assert_eq!(rows[150].mode, Mode::Parcel); // 250 lb
}

#[test]
fn crossover_none_when_parcel_always_wins() {
    let rows = sweep_weight(&one_box(20.0, 14.0, 10.0, 12.0), &rates(), 10.0, 90.0, 10.0); // LTL needs 100 lb
    assert_eq!(rows.len(), 9);
    assert!(crossover(&rows).is_none());
}

// Checks

#[test]
fn rates_valid_default() {
    assert_eq!(validate_rates(&parse(DEFAULT_RATES).unwrap()), Vec::<String>::new());
}

#[test]
fn rates_missing_key() {
    let text = DEFAULT_RATES.replace("\"zones\"", "\"zones_x\"").replace("\"dim_divisor\"", "\"dim_divisor_x\"");
    let e = validate_rates(&parse(&text).unwrap());
    assert!(e.iter().any(|m| m.contains("parcel.zones")));
    assert!(e.iter().any(|m| m.contains("dim_divisor")));
}

#[test]
fn rates_bad_class_ref() {
    let text = DEFAULT_RATES.replace("{\"min_pcf\": 50, \"class\": \"50\"}", "{\"min_pcf\": 50, \"class\": \"999\"}");
    assert_ne!(text, DEFAULT_RATES);
    let e = validate_rates(&parse(&text).unwrap());
    assert_eq!(e, vec!["ltl.density_classes[0].class 999 is not in class_factor".to_string()]);
}

#[test]
fn rates_other_bad_values() {
    let text = DEFAULT_RATES
        .replace("\"dim_divisor\": 139", "\"dim_divisor\": 0")
        .replace("\"discount_pct\": 50", "\"discount_pct\": 101")
        .replace("{\"min_lb\": 0, \"factor\": 1.00}", "{\"min_lb\": 5, \"factor\": 1.00}")
        .replace("\"fuel_pct\": 14.0", "\"fuel_pct\": \"x\"");
    let e = validate_rates(&parse(&text).unwrap());
    assert_eq!(e.len(), 4, "{:?}", e);
    assert!(Rates::from_json(&parse(&text).unwrap()).is_err());
}

#[test]
fn rates_not_an_object() {
    assert_eq!(validate_rates(&parse("42").unwrap()), vec!["Rates is not an object".to_string()]);
}

#[test]
fn shipment_bad_qty() {
    let r = rates();
    let fraction = parse(r#"{"pieces": [{"qty": 1.5, "l": 10, "w": 10, "h": 10, "weight": 5}], "zone": "4"}"#).unwrap();
    assert!(validate_shipment_json(&fraction, &r).iter().any(|m| m.contains("qty must be an integer")));
    let zero = parse(r#"{"pieces": [{"qty": 0, "l": 10, "w": 10, "h": 10, "weight": 5}], "zone": "4"}"#).unwrap();
    assert!(validate_shipment_json(&zero, &r).iter().any(|m| m.contains("qty must be above 0")));
}

#[test]
fn shipment_unknown_zone() {
    let r = rates();
    let bad = parse(r#"{"pieces": [{"qty": 1, "l": 10, "w": 10, "h": 10, "weight": 5}], "zone": "9"}"#).unwrap();
    assert!(validate_shipment_json(&bad, &r).iter().any(|m| m.contains("zone 9")));
    let good = parse(r#"{"pieces": [{"qty": 1, "l": 10, "w": 10, "h": 10, "weight": 5}], "zone": 4}"#).unwrap();
    assert_eq!(validate_shipment_json(&good, &r), Vec::<String>::new());
}

#[test]
fn cents_rounding_half_up() {
    assert_eq!(round_cents(0.125), 13);
    assert_eq!(round_cents(1.005), 101);
    assert_eq!(round_cents(2.675), 268);
    assert_eq!(cents_to_text(5), "$0.05");
    assert_eq!(cents_to_text(-1234), "-$12.34");
}
