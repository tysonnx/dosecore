# dosecore

## what it is

core logic for a dose tracking app, in rust. schedules, vials, injection sites,
level estimates and a plain text log. builds for ios/android via uniffi and for
the web via wasm.

no deps by default, works offline, and it never reads the clock. anything that
needs the time takes `now` (unix secs) as an argument, so tests don't have to
fake anything.

note: the level estimates are a rough model, not medical advice.

## why i built it

dose trackers usually have the same logic written three times, in swift, kotlin
and js. this keeps it in one place and runs on-device.

## what it does

- schedule: daily, every n days, weekly or specific weekdays, with optional
  on/off cycles (8 weeks on, 4 off etc). due times, missed doses with a grace
  window, adherence %
- vial: mg/ml, ml and u-100 units per dose, blends (one vial, several
  compounds), doses left, overdraw check, runout date from the schedule (expiry
  counts), reorder alert x days before
- sites: abdomen / thigh / glute / deltoid, left and right. suggests the least
  recently used one, skips sore ones, rested / recovering / overused per site
- levels: bateman equation (one compartment + absorption) from half-life and
  absorption half-life. ka == ke doesn't blow up
- store: append-only text log, one event per line (dose, refill, site_sore,
  note). bad lines get skipped and reported. encrypted export with
  chacha20poly1305 behind the `encrypt` feature

the log looks like:

```
# dosecore log v1
1795244400 refill lot=bt-2611 contents=bpc-157:10,tb-500:10 water_ml=2 expiry=1800432000
1795246800 dose compound=bpc-157 mg=0.25 site=abdomen-right lot=bt-2611
1796108400 site_sore site=thigh-left
1796108400 note text=left%20thigh%20a%20bit%20red
```

## how to run

```
cargo test
cargo test --features encrypt,ffi
cargo run                        # demo for right now
cargo run -- --now 1767225600    # demo at a fixed time
cargo run -- --log               # dump the sample log
cargo bench
```

the demo prints the next 7 days, missed doses, vial runout, next site and an
ascii sparkline of the levels.

the web demo is live at https://tysonnx.github.io/dosecore/ (ci rebuilds it
on every push to main). to run it locally you need the wasm32 target and
wasm-bindgen-cli at the same version as in Cargo.lock:

```
rustup target add wasm32-unknown-unknown
sh web/build.sh
python3 -m http.server -d web 8000
```

swift / kotlin:

```
cargo build --release --lib --features ffi
cargo run --features ffi --bin uniffi-bindgen -- generate \
  --library target/release/libdosecore.so --language kotlin --out-dir bindings/kotlin
```

`--language swift` for swift. the lib is `.dylib` on mac and `.dll` on windows.
there's also a staticlib for ios.

## how it's laid out

```
src/time.rs       date helpers
src/schedule.rs   schedules, cycles, missed, adherence
src/vial.rs       concentration, blends, runout
src/sites.rs      site rotation
src/levels.rs     level curve
src/store.rs      log format, encrypted export
src/demo.rs       sample data + report (cli and web use it)
src/main.rs       cli
src/wasm.rs       wasm exports (feature "wasm")
src/ffi.rs        uniffi exports (feature "ffi")
benches/year.rs
web/              demo page
```

## benchmark numbers

1 year, 10 compounds with different schedules, hourly curve each. 1490 doses,
87,610 points.

```
                         github actions (ubuntu)   my laptop (windows)
schedule + curve         ~123µs                    ~540µs
schedule + curve values  ~105µs                    ~440µs
```

laptop numbers jump around a lot, the ci ones are more stable.

## what's next

- levels for every compound in a blend, not just the logged one
- shelf life after mixing
- monthly interval
- titration (dose changing over time)
- swift package + android aar build
