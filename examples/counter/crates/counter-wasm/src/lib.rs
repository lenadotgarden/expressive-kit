//! # counter-wasm
//!
//! The whole WASM surface of the counter app (`Engine`, `registry`, `version`), generated from the
//! domain's command table by `kit-wasm-bindings`.

kit_wasm_bindings::export_engine!(counter_domain::Counter);
