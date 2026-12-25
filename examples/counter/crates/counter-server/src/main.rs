//! `counter-server`: the whole `main` is one call into kit-server.

#[cfg(feature = "embed-web")]
#[derive(rust_embed::RustEmbed)]
#[folder = "../../web/dist"]
#[allow_missing = true]
struct Web;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    #[cfg(feature = "embed-web")]
    let embedded = Some(kit_server::web::Assets::from_rust_embed::<Web>());
    #[cfg(not(feature = "embed-web"))]
    let embedded = None;
    kit_server::cli::run::<counter_server::CounterApp>(embedded).await
}
