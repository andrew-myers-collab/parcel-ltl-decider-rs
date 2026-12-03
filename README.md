# parcel-ltl-decider-rs

[![ci](https://github.com/andrew-myers-collab/parcel-ltl-decider-rs/actions/workflows/ci.yml/badge.svg)](https://github.com/andrew-myers-collab/parcel-ltl-decider-rs/actions/workflows/ci.yml)

A shipper must choose between sending a shipment as parcel boxes or as LTL (less-than-truckload) freight, and dimensional weight changes the answer. This command-line tool computes billable weight, parcel cost, and LTL cost from editable rate tables, picks the cheaper eligible mode, and finds the weight at which the choice flips. It is a Rust port of the JavaScript project `parcel-ltl-decider`, with the same rules, rule codes, and cent rounding. Rust stable, edition 2021, no dependencies.

All rates and all sample data are synthetic. The rates are not any carrier's rates. The freight classes are a simplified teaching table, not NMFC.

## Quick start

```
cargo run --quiet -- demo                 # decision for each sample shipment, then the crossover
cargo test                                # unit, golden, and command-line tests
cargo run --quiet -- decide               # JSON report for the sample shipments
cargo run --quiet -- sweep --name five-box-near-crossover --from 100 --to 500 --step 1
cargo run --quiet -- validate --rates golden/validate/rates.json
```

Commands:

- `demo`: the text report below.
- `decide [--rates FILE] [--shipments FILE]`: one JSON object per shipment.
- `sweep --name NAME --from LB --to LB --step LB [--rates FILE] [--shipments FILE]`: JSON sweep rows and the crossover row (or `null`).
- `validate [--rates FILE]`: the JSON list of rate problems.

Without `--rates`, the built-in `rates.default.json` is used. Without `--shipments`, the built-in `samples/shipments.json` is used. Exit codes: `0` done, `1` the rate tables fail the check, `2` usage, file, or JSON error.

## Sample output

Output of `cargo run --quiet -- demo`. The golden test `golden_demo_text` pins this text to the output of the original tool (`golden/demo.txt`).

```
small-light-box          parcel $27.38  ltl n/a (LTL_MIN_WEIGHT)  -> PARCEL
light-bulky-box          parcel $238.26  ltl n/a (LTL_MIN_WEIGHT)  -> PARCEL
heavy-60lb-box           parcel $70.22  ltl n/a (LTL_MIN_WEIGHT)  -> PARCEL
oversize-110in           parcel n/a (PARCEL_LENGTH)  ltl n/a (LTL_MIN_WEIGHT)  -> NONE
two-pallet-ltl           parcel n/a (PARCEL_WEIGHT,PARCEL_GIRTH)  ltl $105.41  -> LTL
five-box-near-crossover  parcel $407.55  ltl $256.20  -> LTL
Crossover at 251 lb: LTL $256.20 cheaper than parcel $324.90
```

One object from `decide` (shortened):

```json
{
  "name": "two-pallet-ltl",
  "mode": "ltl",
  "parcel": {
    "eligible": false,
    "reasons": [
      "PARCEL_WEIGHT: box weight 500 lb is over the 150 lb limit",
      "PARCEL_GIRTH: length plus girth 224 in is over the 165 in limit"
    ],
    "cents": 118032,
    "lines": [ ... ]
  },
  "ltl": {
    "eligible": true,
    "reasons": [],
    "cents": 10541,
    "lines": [
      { "code": "LINEHAUL", "label": "Linehaul, class 100, break factor 0.72", "cents": 8640 },
      { "code": "FUEL", "label": "Fuel surcharge", "cents": 1901 }
    ],
    "density": 9.375,
    "freightClass": "100"
  },
  "savingsCents": 0,
  "reason": "Only LTL is eligible. PARCEL_WEIGHT: box weight 500 lb is over the 150 lb limit; PARCEL_GIRTH: length plus girth 224 in is over the 165 in limit"
}
```

## Rules

Money is integer cents (`i64`). `round_cents(x) = floor(x * 100 + 0.5 + 1e-9)`. Rate tables are in dollars.

Parcel (each unit of a piece line is one box; cost per box times `qty`):

1. Round each side up to a whole inch. Dimensional weight is the rounded volume divided by `dim_divisor` (default 139).
2. Billable weight is `ceil(max(actual, dimWeight))`.
3. Sort the rounded sides `a >= b >= c`. Girth is `2 * (b + c)`. Length plus girth is `a + girth`.
4. A box is eligible when `actual <= max_weight_lb`, `a <= max_length_in`, and length plus girth `<= max_length_plus_girth_in`. Reason codes: `PARCEL_WEIGHT`, `PARCEL_LENGTH`, `PARCEL_GIRTH`.
5. Large package: length plus girth over 130 raises billable weight to `large_package_min_billable_lb` and adds the large package surcharge.
6. Additional handling: `a > 48`, or `b > 30`, or actual weight over 50 lb. Not combined with large package.
7. Box rate: `(base + per_lb * billable) * (1 - discount_pct / 100)`.
8. Fuel is `fuel_pct` of rate plus surcharges, rounded per box.

LTL (each unit is a handling unit):

9. `totalLb = sum(qty * weight)`, `cubeFt = sum(qty * l * w * h) / 1728` with the entered sides, `density = totalLb / cubeFt`.
10. Class: the first `density_classes` row (by `min_pcf` descending) with `density >= min_pcf`.
11. Eligible only when `totalLb >= min_weight_lb` (`LTL_MIN_WEIGHT`).
12. Break factor: the `weight_breaks` row with the largest `min_lb <= totalLb`. Also price the next break at its own minimum weight and use the lower charge (`WEIGHT_BREAK`).
13. Linehaul is `max(min_charge, charge)` (`MIN_CHARGE`). Then liftgate and residential, if set. Fuel is `fuel_pct` of linehaul plus accessorials.

Decision and sweep:

14. Both eligible: the lower total wins; a tie picks parcel. One eligible: that mode wins. None eligible: mode `none` with all reasons. A bad shipment gives mode `none` and `INVALID_SHIPMENT`.
15. The sweep scales every piece weight by `t / totalLb` for `t = from, from + step, ...` up to `to`. The crossover is the first row where the mode is `ltl`.

## Golden files

`golden/` holds inputs and the JSON outputs of the original tool, made with Node 22 on its own code:

- `samples/`, `edge/`, `tie-rates/`, `discount-rates/`: `rates.json` + `shipments.json` -> `expected.json` (one decision per shipment).
- `sweep/`: `params.json` (four sweeps) -> `expected.json` (rows and crossover).
- `validate/`: a rate file with 12 problems -> `expected.json` (the messages).
- `demo.txt`: the text of the original demo.

The tests in `tests/golden.rs` compare the port with these files. Numbers must agree within 1e-9 (relative); cents agree exactly; text must match exactly.

## Design notes

- `src/json.rs` is a small JSON reader and pretty writer in place of a crate. Objects keep key order, and `keys()` follows the JavaScript `Object.keys` order, so check messages come out in the same order as the original.
- The rate check runs on the raw JSON (`validate_rates`), and only valid rates become the typed `Rates` struct. The quote code can then use plain `f64` fields.
- A shipment is checked twice: on the raw JSON for the report (so "is missing" and "is not a finite number" stay apart), and on the typed value inside `decide` (the sweep builds typed shipments).
- Number text in messages (`fmt_num`) follows the JavaScript rules for the ranges this tool uses: `500` not `500.0`.
- Floating-point steps run in the same order as the original, so rounding to cents gives the same results.

## Differences from the original

- No web page (`index.html`): no rates editor, no `localStorage`, no browser tables. The `validate` command takes the place of the Validate button.
- The original is a library plus a demo script; this port adds a command line (`decide`, `sweep`, `validate`) with JSON output and exit codes, because a Rust binary needs an entry point. The original has no exit codes.
- `decide` and `sweep` refuse rate tables that fail the check (exit 1). The original `decide` does not check the rates.
- A density class value is kept as text. The original keeps a number class as a number in its output.
- Some inputs that make the original throw a JavaScript error (for example a `null` weight break row) give a check message here instead.
- Numbers below 1e-6 or above 1e21 print without exponent form in messages.

## Limits

- The rates are synthetic. They are not real carrier rates.
- The density table is a simplified teaching table. It is not NMFC and does not follow any current tariff.
- No live rates, address or zone lookup, hazardous goods, international, insurance, pickup scheduling, or metric units.
- Inches, pounds, and US dollars only.

## Data

All data in this repository is synthetic.

## License

MIT. See `LICENSE`.
