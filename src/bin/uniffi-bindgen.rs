// generates swift / kotlin bindings from the built library, e.g.
//   cargo run --features ffi --bin uniffi-bindgen -- generate \
//     --library target/release/libdosecore.so --language kotlin --out-dir bindings/kotlin
fn main() {
    uniffi::uniffi_bindgen_main()
}
