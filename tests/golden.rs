// Golden tests: the outputs in golden/ come from the original JavaScript tool.
// The port must give the same values (numbers within 1e-9, money in exact cents).

use std::path::PathBuf;
use std::process::Command;

use parcel_ltl_decider_rs::json::{diff, parse, Json};
use parcel_ltl_decider_rs::rates::validate_rates;
use parcel_ltl_decider_rs::{decide_report, demo_text, load_rates, sweep_report};

fn golden(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("golden").join(rel)
}

fn read(rel: &str) -> String {
    let text = std::fs::read_to_string(golden(rel)).unwrap();
    // A Windows checkout can have CRLF line ends.
    text.replace("\r\n", "\n")
}

fn read_json(rel: &str) -> Json {
    parse(&read(rel)).unwrap()
}

fn check_decide_case(case: &str) {
    let rates = load_rates(&read(&format!("{}/rates.json", case))).unwrap();
    let shipments = read_json(&format!("{}/shipments.json", case));
    let got = decide_report(&shipments, &rates).unwrap();
    let want = read_json(&format!("{}/expected.json", case));
    assert_eq!(diff(&got, &want, case), None);
}

#[test]
fn golden_samples() {
    check_decide_case("samples");
}

#[test]
fn golden_edge_cases() {
    check_decide_case("edge");
}

#[test]
fn golden_tie_rates() {
    check_decide_case("tie-rates");
}

#[test]
fn golden_discount_rates() {
    check_decide_case("discount-rates");
}

#[test]
fn golden_sweeps() {
    let rates = load_rates(&read("sweep/rates.json")).unwrap();
    let shipments = read_json("sweep/shipments.json");
    let params = match read_json("sweep/params.json") {
        Json::Arr(items) => items,
        _ => panic!("params must be a list"),
    };
    let want = match read_json("sweep/expected.json") {
        Json::Arr(items) => items,
        _ => panic!("expected must be a list"),
    };
    assert_eq!(params.len(), want.len());
    for (i, p) in params.iter().enumerate() {
        let name = match p.get("name") {
            Some(Json::Str(s)) => s.clone(),
            _ => panic!("param needs a name"),
        };
        let n = |k: &str| -> f64 { p.get(k).and_then(|v| v.num()).unwrap() };
        let got = sweep_report(&shipments, &rates, &name, n("from"), n("to"), n("step")).unwrap();
        assert_eq!(diff(&got, &want[i], &format!("sweep[{}]", i)), None);
    }
}

#[test]
fn golden_validate_messages() {
    let got: Vec<Json> = validate_rates(&read_json("validate/rates.json"))
        .into_iter()
        .map(Json::Str)
        .collect();
    assert_eq!(diff(&Json::Arr(got), &read_json("validate/expected.json"), "validate"), None);
}

#[test]
fn golden_demo_text() {
    assert_eq!(demo_text().unwrap(), read("demo.txt"));
}

#[test]
fn golden_files_present() {
    for case in ["samples", "edge", "tie-rates", "discount-rates", "sweep", "validate"] {
        assert!(golden(&format!("{}/expected.json", case)).is_file(), "{}", case);
    }
}

// Command line

fn cli(args: &[&str]) -> (i32, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_parcel-ltl-decider-rs"))
        .args(args)
        .output()
        .unwrap();
    let code = out.status.code().unwrap_or(-1);
    (code, String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"))
}

#[test]
fn cli_demo_matches_golden() {
    let (code, text) = cli(&["demo"]);
    assert_eq!(code, 0);
    assert_eq!(text, read("demo.txt"));
}

#[test]
fn cli_decide_matches_golden() {
    let rates = golden("edge/rates.json");
    let ships = golden("edge/shipments.json");
    let (code, text) = cli(&["decide", "--rates", rates.to_str().unwrap(), "--shipments", ships.to_str().unwrap()]);
    assert_eq!(code, 0);
    assert_eq!(diff(&parse(&text).unwrap(), &read_json("edge/expected.json"), "cli"), None);
}

#[test]
fn cli_sweep_reports_crossover() {
    let (code, text) = cli(&["sweep", "--name", "five-box-near-crossover", "--from", "100", "--to", "500", "--step", "1"]);
    assert_eq!(code, 0);
    let got = parse(&text).unwrap();
    let cross = got.get("crossover").unwrap();
    assert_eq!(cross.get("totalLb").and_then(|v| v.num()), Some(251.0));
}

#[test]
fn cli_validate_exit_codes() {
    let (ok_code, ok_text) = cli(&["validate"]);
    assert_eq!(ok_code, 0);
    assert_eq!(ok_text.trim(), "[]");
    let bad = golden("validate/rates.json");
    let (bad_code, bad_text) = cli(&["validate", "--rates", bad.to_str().unwrap()]);
    assert_eq!(bad_code, 1);
    assert_eq!(diff(&parse(&bad_text).unwrap(), &read_json("validate/expected.json"), "cli"), None);
    let (decide_code, _) = cli(&["decide", "--rates", bad.to_str().unwrap()]);
    assert_eq!(decide_code, 1);
}

#[test]
fn cli_usage_errors_exit_2() {
    assert_eq!(cli(&[]).0, 2);
    assert_eq!(cli(&["fly"]).0, 2);
    assert_eq!(cli(&["decide", "--bogus", "x"]).0, 2);
    assert_eq!(cli(&["sweep", "--name", "small-light-box", "--from", "10", "--to", "x", "--step", "1"]).0, 2);
    assert_eq!(cli(&["sweep", "--name", "no-such", "--from", "1", "--to", "2", "--step", "1"]).0, 2);
}
