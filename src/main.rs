//! Command line for the parcel versus LTL decider.
//! Exit codes: 0 = done, 1 = the rate tables fail the check, 2 = usage, file, or JSON error.

use std::process::ExitCode;

use parcel_ltl_decider_rs::json::{self, Json};
use parcel_ltl_decider_rs::rates::{validate_rates, Rates};
use parcel_ltl_decider_rs::{decide_report, demo_text, sweep_report, DEFAULT_RATES, SAMPLE_SHIPMENTS};

const USAGE: &str = "usage:
  parcel-ltl-decider-rs demo
  parcel-ltl-decider-rs decide   [--rates FILE] [--shipments FILE]
  parcel-ltl-decider-rs sweep    --name NAME --from LB --to LB --step LB [--rates FILE] [--shipments FILE]
  parcel-ltl-decider-rs validate [--rates FILE]

Without --rates the built-in synthetic rates are used. Without --shipments the built-in
synthetic samples are used. decide, sweep, and validate print JSON.
Exit codes: 0 done, 1 rates fail the check, 2 usage, file, or JSON error.
";

/// Text for stdout or stderr, and the exit code.
struct Outcome {
    text: String,
    code: u8,
}

fn done(text: String) -> Outcome {
    Outcome { text, code: 0 }
}

fn fail(text: String, code: u8) -> Outcome {
    Outcome { text, code }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = run(&args);
    if out.code == 0 {
        print!("{}", out.text);
    } else {
        eprint!("{}", out.text);
    }
    ExitCode::from(out.code)
}

fn run(args: &[String]) -> Outcome {
    let command = match args.first() {
        Some(c) => c.as_str(),
        None => return fail(USAGE.to_string(), 2),
    };
    let rest = &args[1..];
    match command {
        "demo" => {
            if !rest.is_empty() {
                return fail(USAGE.to_string(), 2);
            }
            match demo_text() {
                Ok(text) => done(text),
                Err(e) => fail(format!("error: {}\n", e), 2),
            }
        }
        "decide" => run_decide(rest),
        "sweep" => run_sweep(rest),
        "validate" => run_validate(rest),
        "help" | "--help" | "-h" => done(USAGE.to_string()),
        _ => fail(format!("unknown command {}\n{}", command, USAGE), 2),
    }
}

/// Read `--name value` pairs. Each flag must be in `allowed` and must have a value.
fn parse_flags(args: &[String], allowed: &[&str]) -> Result<Vec<(String, String)>, String> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        if !allowed.contains(&flag) {
            return Err(format!("unknown option {}", flag));
        }
        let value = match args.get(i + 1) {
            Some(v) => v.clone(),
            None => return Err(format!("{} needs a value", flag)),
        };
        out.push((flag.to_string(), value));
        i += 2;
    }
    Ok(out)
}

fn flag_value(flags: &[(String, String)], name: &str) -> Option<String> {
    flags.iter().rev().find(|(k, _)| k.as_str() == name).map(|(_, v)| v.clone())
}

fn read_text(path: Option<String>, fallback: &str) -> Result<String, String> {
    match path {
        Some(p) => std::fs::read_to_string(&p).map_err(|e| format!("cannot read {}: {}", p, e)),
        None => Ok(fallback.to_string()),
    }
}

fn read_json(path: Option<String>, fallback: &str) -> Result<Json, String> {
    let text = read_text(path, fallback)?;
    json::parse(&text)
}

/// Load and check the rates. On failure, give the outcome to return.
fn load_rates(flags: &[(String, String)]) -> Result<Rates, Outcome> {
    let v = match read_json(flag_value(flags, "--rates"), DEFAULT_RATES) {
        Ok(v) => v,
        Err(e) => return Err(fail(format!("error: {}\n", e), 2)),
    };
    match Rates::from_json(&v) {
        Ok(r) => Ok(r),
        Err(errs) => Err(fail(format!("error: the rates fail the check:\n  {}\n", errs.join("\n  ")), 1)),
    }
}

fn run_decide(args: &[String]) -> Outcome {
    let flags = match parse_flags(args, &["--rates", "--shipments"]) {
        Ok(f) => f,
        Err(e) => return fail(format!("error: {}\n{}", e, USAGE), 2),
    };
    let rates = match load_rates(&flags) {
        Ok(r) => r,
        Err(o) => return o,
    };
    let shipments = match read_json(flag_value(&flags, "--shipments"), SAMPLE_SHIPMENTS) {
        Ok(v) => v,
        Err(e) => return fail(format!("error: {}\n", e), 2),
    };
    match decide_report(&shipments, &rates) {
        Ok(report) => done(format!("{}\n", json::to_pretty(&report))),
        Err(e) => fail(format!("error: {}\n", e), 2),
    }
}

fn number_flag(flags: &[(String, String)], name: &str) -> Result<f64, String> {
    match flag_value(flags, name) {
        None => Err(format!("{} is required", name)),
        Some(text) => match text.trim().parse::<f64>() {
            Ok(x) if x.is_finite() => Ok(x),
            _ => Err(format!("{} must be a number, not {}", name, text)),
        },
    }
}

fn run_sweep(args: &[String]) -> Outcome {
    let flags = match parse_flags(args, &["--rates", "--shipments", "--name", "--from", "--to", "--step"]) {
        Ok(f) => f,
        Err(e) => return fail(format!("error: {}\n{}", e, USAGE), 2),
    };
    let name = match flag_value(&flags, "--name") {
        Some(n) => n,
        None => return fail(format!("error: --name is required\n{}", USAGE), 2),
    };
    let mut nums: Vec<f64> = Vec::new();
    for key in ["--from", "--to", "--step"] {
        match number_flag(&flags, key) {
            Ok(x) => nums.push(x),
            Err(e) => return fail(format!("error: {}\n{}", e, USAGE), 2),
        }
    }
    let rates = match load_rates(&flags) {
        Ok(r) => r,
        Err(o) => return o,
    };
    let shipments = match read_json(flag_value(&flags, "--shipments"), SAMPLE_SHIPMENTS) {
        Ok(v) => v,
        Err(e) => return fail(format!("error: {}\n", e), 2),
    };
    match sweep_report(&shipments, &rates, &name, nums[0], nums[1], nums[2]) {
        Ok(report) => done(format!("{}\n", json::to_pretty(&report))),
        Err(e) => fail(format!("error: {}\n", e), 2),
    }
}

fn run_validate(args: &[String]) -> Outcome {
    let flags = match parse_flags(args, &["--rates"]) {
        Ok(f) => f,
        Err(e) => return fail(format!("error: {}\n{}", e, USAGE), 2),
    };
    let v = match read_json(flag_value(&flags, "--rates"), DEFAULT_RATES) {
        Ok(v) => v,
        Err(e) => return fail(format!("error: {}\n", e), 2),
    };
    let errs = validate_rates(&v);
    let list = Json::Arr(errs.iter().map(|e| Json::Str(e.clone())).collect());
    let text = format!("{}\n", json::to_pretty(&list));
    // The error list goes to stdout in both cases, so a script can read it.
    if errs.is_empty() {
        done(text)
    } else {
        print!("{}", text);
        fail(String::new(), 1)
    }
}
