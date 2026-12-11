# dosecore

## what it is

the core logic for a dose tracking app, written once in rust. schedules, vials,
injection sites, estimated levels and a plain text log. the same code builds for
ios and android (through uniffi) and for the web (through wasm).

no dependencies by default. it works fully offline and never reads the clock:
every function that cares about time takes `now` as unix seconds, so the same
inputs always give the same output and tests don't need to fake time.

level estimates are a rough model, not medical advice.

## why i built it

dose trackers tend to keep the same logic three times over, in swift, kotlin and
js. this keeps it in one place and runs it on-device.

## what it does

- **schedule**: daily, every n days, weekly, or picked weekdays. optional on/off
  cycles (like 8 weeks on, 4 off) that pause doses automatically. due times in a
  range, missed doses with a grace window, and adherence percent.
- **vial**: mg/ml, ml and u-100 syringe units for a dose, and blends where one
  draw holds several compounds. tracks doses left, refuses to overdraw, and
  works out the runout date from the schedule (expiry counts too) and when to
  reorder.
- **sites**: left/right abdomen, thigh, glute and deltoid. suggests the least
  recently used site, skips ones marked sore, and labels each one rested,
  recovering or overused.
- **levels**: estimated amount in the body from dose history. it uses a
  one-compartment model with first-order absorption (the bateman equation),
  driven by half-life and absorption half-life. ka == ke is handled without nan.
- **store**: append-only text log, one event per line (dose, refill, site_sore,
  note). bad lines are skipped and reported, never a panic. optional encrypted
  export (chacha20-poly1305) behind the `encrypt` feature.

a log looks like this:

```
# dosecore log v1
1795244400 refill lot=bt-2611 contents=bpc-157:10,tb-500:10 water_ml=2 expiry=1800432000
1795246800 dose compound=bpc-157 mg=0.25 site=abdomen-right lot=bt-2611
1796108400 site_sore site=thigh-left
1796108400 note text=left%20thigh%20a%20bit%20red
```

## how to run

```
cargo test                          # everything
cargo test --features encrypt,ffi   # plus the optional bits
cargo run                           # cli demo for right now
cargo run -- --now 1767225600       # cli demo at a fixed time
cargo run -- --log                  # print the sample log
cargo bench                         # the 1 year benchmark
```

the cli prints the next 7 days of doses, missed doses and adherence, vial
runout and reorder dates, the next site and an ascii sparkline of estimated
levels.

browser demo (needs `rustup target add wasm32-unknown-unknown` and a
`wasm-bindgen-cli` matching the version in Cargo.lock):

```
sh web/build.sh
python3 -m http.server -d web 8000   # then open localhost:8000
```

swift / kotlin bindings:

```
cargo build --release --lib --features ffi
cargo run --features ffi --bin uniffi-bindgen -- generate \
  --library target/release/libdosecore.so --language kotlin --out-dir bindings/kotlin
```

use `--language swift` for swift. on macos the library is `libdosecore.dylib`,
on windows `dosecore.dll`. the crate also builds a `staticlib` for ios.

## how it's laid out

```
src/
  time.rs       unix seconds <-> dates, weekday, formatting. no clock
  schedule.rs   intervals, cycles, due / missed / adherence
  vial.rs       concentration, units, blends, draw, runout, reorder
  sites.rs      site rotation and rest status
  levels.rs     bateman level estimates and curves
  store.rs      text log parse / serialize, vial state from log, encrypted export
  demo.rs       sample protocol + text report, shared by the cli and web page
  main.rs       cli demo
  wasm.rs       wasm-bindgen exports        (feature "wasm")
  ffi.rs        uniffi exports              (feature "ffi")
  bin/uniffi-bindgen.rs
benches/year.rs 1 year, 10 compounds
web/            static demo page
```

every function that needs time takes `now`. the only clock reads are in
`main.rs` and the web page.

## benchmark numbers

`cargo bench`: 10 compounds with mixed schedules and cycles over one year.
that's 1490 doses and an hourly curve for each compound, 87,610 points in
total. release build on a windows laptop, 1000 runs:

```
schedule + curve (t, mg)     median   541µs  p10   507µs  p90   764µs
schedule + curve values      median   437µs  p10   349µs  p90   483µs
```

numbers move around run to run on this machine (power management). between
doses the curve is a table lookup per point instead of summing every past
dose, so the cost grows with points + doses, not points x doses. writing the
87k output points is already a good chunk of the time.

## what's next

- per-compound absorption for blends (right now levels follow the logged
  compound)
- reconstitution shelf life (days after mixing) as a separate expiry
- a monthly interval
- titration steps (dose that changes over time)
- swift package and android aar build scripts
