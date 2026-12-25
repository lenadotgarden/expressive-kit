//! Static web app: a directory (`<PREFIX>_WEB_DIR`) or files embedded in the app's binary (feature
//! `embed-web`, see [`Assets::from_rust_embed`]), with SPA fallback to `index.html`.

use crate::error::ApiError;
use axum::body::Body;
use axum::http::{HeaderValue, Method, Request, StatusCode, header};
use axum::response::{IntoResponse, Response};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

/// Reads one embedded file: `(bytes, etag)`.
pub type EmbeddedGet = fn(&str) -> Option<(Vec<u8>, String)>;

#[cfg(feature = "embed-web")]
fn embedded_get<E: rust_embed::RustEmbed>(rel: &str) -> Option<(Vec<u8>, String)> {
    let f = E::get(rel)?;
    let hash = f
        .metadata
        .sha256_hash()
        .iter()
        .take(8)
        .fold(String::new(), |mut h, b| {
            let _ = std::fmt::Write::write_fmt(&mut h, format_args!("{b:02x}"));
            h
        });
    Some((f.data.into_owned(), format!("\"{hash}\"")))
}

/// Where static files come from.
#[derive(Debug, Clone)]
pub enum Assets {
    /// A directory on disk.
    Dir(PathBuf),
    /// Compiled into the binary (see [`Assets::from_rust_embed`]).
    Embedded(EmbeddedGet),
    /// Nothing to serve.
    None,
}

struct Asset {
    bytes: Vec<u8>,
    etag: String,
}

impl Assets {
    /// Pick the source: the configured directory wins over embedded files.
    pub fn from_dir(dir: Option<&Path>, embedded: Option<EmbeddedGet>) -> Self {
        match (dir, embedded) {
            (Some(d), _) => Assets::Dir(d.to_path_buf()),
            (None, Some(get)) if get("index.html").is_some() => Assets::Embedded(get),
            _ => Assets::None,
        }
    }

    /// An embedded source for a `rust_embed::RustEmbed` type declared in the app's server crate
    /// (`#[derive(RustEmbed)] #[folder = "../../web/dist"] #[allow_missing = true] struct Web;`).
    #[cfg(feature = "embed-web")]
    pub fn from_rust_embed<E: rust_embed::RustEmbed>() -> EmbeddedGet {
        embedded_get::<E>
    }

    async fn load(&self, rel: &str) -> Option<Asset> {
        match self {
            Assets::Dir(root) => {
                let p = root.join(rel);
                let canonical = tokio::fs::canonicalize(&p).await.ok()?;
                let base = tokio::fs::canonicalize(root).await.ok()?;
                if !canonical.starts_with(&base) {
                    return None;
                }
                let p = canonical;
                let meta = tokio::fs::metadata(&p).await.ok()?;
                if !meta.is_file() {
                    return None;
                }
                let bytes = tokio::fs::read(&p).await.ok()?;
                let mtime = meta
                    .modified()
                    .ok()
                    .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_millis());
                Some(Asset {
                    etag: format!("\"{:x}-{:x}\"", bytes.len(), mtime),
                    bytes,
                })
            }
            Assets::Embedded(get) => {
                let (bytes, etag) = get(rel)?;
                Some(Asset { bytes, etag })
            }
            Assets::None => None,
        }
    }
}

fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = s.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Turn a request path into a safe relative path (`None` when it tries to escape).
pub fn sanitize(path: &str) -> Option<String> {
    let decoded = percent_decode(path)?;
    if decoded.contains('\0') || decoded.contains('\\') {
        return None;
    }
    let mut parts = Vec::new();
    for c in Path::new(decoded.trim_start_matches('/')).components() {
        match c {
            Component::Normal(s) => {
                let s = s.to_str()?;
                // dot files (.env, .git, .htaccess, ...) are never served
                if s.starts_with('.') {
                    return None;
                }
                parts.push(s.to_owned());
            }
            Component::CurDir => {}
            _ => return None,
        }
    }
    Some(parts.join("/"))
}

/// MIME type by extension.
pub fn mime_for(path: &str) -> &'static str {
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "webmanifest" => "application/manifest+json",
        "wasm" => "application/wasm",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "txt" => "text/plain; charset=utf-8",
        "xml" => "application/xml",
        _ => "application/octet-stream",
    }
}

/// `Cache-Control` for a served path.
pub fn cache_control(rel: &str) -> &'static str {
    const NO_CACHE: [&str; 6] = [
        "index.html",
        "sw.js",
        "service-worker.js",
        "manifest.webmanifest",
        "version.json",
        "registerSW.js",
    ];
    if NO_CACHE.contains(&rel) {
        "no-cache"
    } else if rel.starts_with("assets/") || rel.starts_with("_app/immutable/") {
        "public, max-age=31536000, immutable"
    } else {
        "public, max-age=3600"
    }
}

fn reserved(path: &str) -> bool {
    ["/api", "/mcp", "/docs", "/healthz"]
        .iter()
        .any(|p| path == *p || path.starts_with(&format!("{p}/")))
}

fn respond(asset: Asset, rel: &str, req: &Request<Body>, cache: &'static str) -> Response {
    if req
        .headers()
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.split(',').any(|t| t.trim() == asset.etag))
    {
        let mut r = StatusCode::NOT_MODIFIED.into_response();
        r.headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
        if let Ok(v) = HeaderValue::from_str(&asset.etag) {
            r.headers_mut().insert(header::ETAG, v);
        }
        return r;
    }
    let mut r = Response::new(Body::from(asset.bytes));
    let h = r.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(mime_for(rel)),
    );
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    if let Ok(v) = HeaderValue::from_str(&asset.etag) {
        h.insert(header::ETAG, v);
    }
    r
}

/// The fallback handler of the router.
pub async fn serve(assets: Arc<Assets>, req: Request<Body>) -> Response {
    if req.method() != Method::GET && req.method() != Method::HEAD {
        return ApiError::new(
            StatusCode::METHOD_NOT_ALLOWED,
            "method_not_allowed",
            "method not allowed",
        )
        .into_response();
    }
    let path = req.uri().path().to_owned();
    if reserved(&path) {
        return ApiError::not_found(format!("no such endpoint: {path}")).into_response();
    }
    if matches!(*assets, Assets::None) {
        return ApiError::not_found(
            "the web app is not configured on this server (set <PREFIX>_WEB_DIR)",
        )
        .into_response();
    }
    let Some(rel) = sanitize(&path) else {
        return ApiError::bad_request("invalid_path", "invalid path").into_response();
    };
    let wanted = if rel.is_empty() {
        "index.html".to_owned()
    } else {
        rel
    };
    if let Some(a) = assets.load(&wanted).await {
        let cache = cache_control(&wanted);
        return respond(a, &wanted, &req, cache);
    }
    let last = wanted.rsplit('/').next().unwrap_or("");
    if last.contains('.') {
        // a missing file (asset, source map, ...) is a real 404, not the SPA shell
        return ApiError::not_found(format!("no such file: /{wanted}")).into_response();
    }
    match assets.load("index.html").await {
        Some(a) => respond(a, "index.html", &req, "no-cache"),
        None => ApiError::not_found("index.html is missing from the web directory").into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_blocks_traversal() {
        assert_eq!(sanitize("/").as_deref(), Some(""));
        assert_eq!(sanitize("/a/b.js").as_deref(), Some("a/b.js"));
        assert_eq!(sanitize("/a/./b").as_deref(), Some("a/b"));
        assert_eq!(sanitize("/../etc/passwd"), None);
        assert_eq!(sanitize("/a/%2e%2e/b"), None);
        assert_eq!(sanitize("/a%5cb"), None);
        assert_eq!(sanitize("/%00"), None);
        assert_eq!(sanitize("/%zz"), None);
        assert_eq!(sanitize("/.env"), None);
        assert_eq!(sanitize("/assets/.git/config"), None);
        assert_eq!(sanitize("/%2eenv"), None);
        assert_eq!(
            sanitize("/a/..b/c").as_deref(),
            None,
            "segments starting with a dot"
        );
    }

    #[test]
    fn cache_and_mime() {
        assert_eq!(cache_control("index.html"), "no-cache");
        assert_eq!(cache_control("sw.js"), "no-cache");
        assert!(cache_control("assets/app-3f2a1b.js").contains("immutable"));
        assert_eq!(cache_control("icons/a.png"), "public, max-age=3600");
        assert_eq!(mime_for("assets/core_bg.wasm"), "application/wasm");
        assert_eq!(mime_for("x.mjs"), "text/javascript; charset=utf-8");
        assert_eq!(mime_for("noext"), "application/octet-stream");
    }

    #[test]
    fn reserved_prefixes() {
        assert!(reserved("/api/v1/nope"));
        assert!(reserved("/mcp"));
        assert!(reserved("/docs/x"));
        assert!(!reserved("/apiary"));
        assert!(!reserved("/habits"));
    }
}

