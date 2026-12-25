//! # kit-wasm-bindings
//!
//! One macro, [`export_engine!`], turns an app domain (`D: CommandSet`) into the JavaScript-facing
//! `wasm-bindgen` surface that `@kit/engine-loader` expects:
//!
//! * `version()` and `registry()` (the command table as JSON, with scopes and flags);
//! * `Engine`: `apply_ops_json`, `dispatch`, `dispatch_apply`, `snapshot_queries`, `export_ops_json`,
//!   `op_count`, `max_hlc`, `has_op`, `verify_chain_json`;
//! * errors are thrown as JS `Error`s whose message is `{"code":..,"message":..}`.
//!
//! The logic lives in [`kit_registry::engine`] (host-testable); the macro only adapts types, so an app's
//! wasm crate is the three lines shown in `USING-THE-KIT.md`.

pub use kit_registry;
pub use wasm_bindgen;

/// Generate the wasm-bindgen surface for the domain type `$dom` (which implements
/// `kit_registry::CommandSet`). Use it once, at the root of the app's `cdylib` crate.
///
/// ```ignore
/// kit_wasm_bindings::export_engine!(my_domain::MyDomain);
/// ```
#[macro_export]
macro_rules! export_engine {
    ($dom:ty) => {
        fn __kit_js_err(
            e: &$crate::kit_registry::engine::ApiError,
        ) -> $crate::wasm_bindgen::JsError {
            $crate::wasm_bindgen::JsError::new(&e.to_json())
        }

        /// Crate version of the app's wasm module.
        #[$crate::wasm_bindgen::prelude::wasm_bindgen(wasm_bindgen = $crate::wasm_bindgen)]
        pub fn version() -> String {
            env!("CARGO_PKG_VERSION").to_owned()
        }

        /// The command registry as JSON.
        #[$crate::wasm_bindgen::prelude::wasm_bindgen(wasm_bindgen = $crate::wasm_bindgen)]
        pub fn registry() -> String {
            $crate::kit_registry::engine::registry_json::<$dom>()
        }

        /// Verify the sealed hash chain of a JSON array of ops without loading them: `{ok, len, head}` or
        /// `{ok: false, error}`.
        #[$crate::wasm_bindgen::prelude::wasm_bindgen(wasm_bindgen = $crate::wasm_bindgen)]
        pub fn verify_chain(ops_json: &str) -> String {
            $crate::kit_registry::engine::Engine::<$dom>::verify_ops(ops_json)
        }

        /// The folded op log plus command dispatch.
        #[$crate::wasm_bindgen::prelude::wasm_bindgen(wasm_bindgen = $crate::wasm_bindgen)]
        pub struct Engine {
            core: $crate::kit_registry::engine::Engine<$dom>,
        }

        #[$crate::wasm_bindgen::prelude::wasm_bindgen(wasm_bindgen = $crate::wasm_bindgen)]
        impl Engine {
            /// An empty engine.
            #[wasm_bindgen(constructor)]
            #[allow(clippy::new_without_default)]
            pub fn new() -> Engine {
                Engine {
                    core: $crate::kit_registry::engine::Engine::new(),
                }
            }

            /// Fold a JSON array of ops; returns `{applied, duplicates, errors}`.
            pub fn apply_ops_json(
                &mut self,
                ops_json: &str,
            ) -> Result<String, $crate::wasm_bindgen::JsError> {
                self.core.apply_ops(ops_json).map_err(|e| __kit_js_err(&e))
            }

            /// Fold ONE op (JSON) as a replica: `{status: "new" | "duplicate"}`.
            pub fn apply(
                &mut self,
                op_json: &str,
            ) -> Result<String, $crate::wasm_bindgen::JsError> {
                self.core.apply(op_json).map_err(|e| __kit_js_err(&e))
            }

            /// The domain's derived views in one JSON document (`CommandSet::derive`).
            pub fn derive(&self, ctx_json: &str) -> Result<String, $crate::wasm_bindgen::JsError> {
                self.core.derive(ctx_json).map_err(|e| __kit_js_err(&e))
            }

            /// Run a command without mutating the state: `{ops, output}`; commands that need the server answer
            /// `needs_server`. `ctx_json` is
            /// `{now, tz_offset_min, device, id_base}`.
            pub fn dispatch(
                &self,
                name: &str,
                input_json: &str,
                ctx_json: &str,
            ) -> Result<String, $crate::wasm_bindgen::JsError> {
                self.core
                    .dispatch_client(name, input_json, ctx_json)
                    .map_err(|e| __kit_js_err(&e))
            }

            /// Run a command and fold its ops in immediately.
            pub fn dispatch_apply(
                &mut self,
                name: &str,
                input_json: &str,
                ctx_json: &str,
            ) -> Result<String, $crate::wasm_bindgen::JsError> {
                self.core
                    .dispatch_apply(name, input_json, ctx_json)
                    .map_err(|e| __kit_js_err(&e))
            }

            /// Run several read commands (`[{name, input}]`) at one instant; returns `[output]`.
            pub fn snapshot_queries(
                &self,
                queries_json: &str,
                ctx_json: &str,
            ) -> Result<String, $crate::wasm_bindgen::JsError> {
                self.core
                    .snapshot_queries(queries_json, ctx_json)
                    .map_err(|e| __kit_js_err(&e))
            }

            /// Every op ordered by HLC (JSON array).
            pub fn export_ops_json(&self) -> String {
                self.core.export_ops()
            }

            /// Number of ops folded in.
            pub fn op_count(&self) -> usize {
                self.core.op_count()
            }

            /// Highest HLC seen (text form).
            pub fn max_hlc(&self) -> String {
                self.core.max_hlc()
            }

            /// Whether an op id is already folded in.
            pub fn has_op(&self, id: &str) -> bool {
                self.core.has_op(id)
            }

            /// Verify the sealed hash chain: `{ok, len, head}` or `{ok:false, error}`.
            pub fn verify_chain_json(&self) -> String {
                self.core.verify_chain()
            }
        }
    };
}
