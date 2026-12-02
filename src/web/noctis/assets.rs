use std::path::{Path as FsPath, PathBuf};

use axum::{
    Router,
    body::{Body, Bytes},
    extract::Path,
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Redirect, Response},
    routing::get,
};
use tokio::{fs, io::AsyncReadExt, sync::mpsc};
use tokio_stream::wrappers::ReceiverStream;

use crate::web::WebState;

pub(super) fn router() -> Router<WebState> {
    Router::new()
        .route("/pob", get(|| async { Redirect::permanent("/pob/") }))
        .route("/pob/", get(pob_index))
        .route("/pob/{*asset}", get(pob_file))
        .route("/poedb", get(|| async { Redirect::permanent("/poedb/") }))
        .route("/poedb/", get(poedb_index))
        .route("/poedb/{*asset}", get(poedb_file))
        .route("/poe2db", get(|| async { Redirect::permanent("/poe2db/") }))
        .route("/poe2db/", get(poedb_index))
        .route("/poe2db/{*asset}", get(poedb_file))
}

async fn pob_index(method: Method) -> Response {
    serve("POB_STATIC_DIR", "", "index.html", method, true).await
}

async fn pob_file(method: Method, Path(asset): Path<String>) -> Response {
    serve("POB_STATIC_DIR", "", &asset, method, true).await
}

async fn poedb_index(method: Method, uri: Uri) -> Response {
    let base = mirror_directory(&uri);
    serve("POEDB_STATIC_DIR", base, "index.html", method, false).await
}

async fn poedb_file(method: Method, uri: Uri, Path(asset): Path<String>) -> Response {
    let base = mirror_directory(&uri);
    serve("POEDB_STATIC_DIR", base, &asset, method, false).await
}

fn mirror_directory(uri: &Uri) -> &'static str {
    if uri.path().starts_with("/poe2db/") {
        "poe2db"
    } else {
        "poedb"
    }
}

fn asset_type(path: &str) -> Option<(&'static str, bool)> {
    if path.len() > 1024
        || path.split('/').any(|part| {
            part.is_empty()
                || part.starts_with('.')
                || part
                    .chars()
                    .any(|c| matches!(c, '\\' | ':') || c.is_control())
                || part.ends_with(['.', ' '])
        })
    {
        return None;
    }
    Some(
        match FsPath::new(path)
            .extension()?
            .to_str()?
            .to_ascii_lowercase()
            .as_str()
        {
            "html" => ("text/html; charset=utf-8", true),
            "css" => ("text/css; charset=utf-8", false),
            "js" | "mjs" => ("text/javascript; charset=utf-8", false),
            "json" => ("application/json", false),
            "wasm" => ("application/wasm", false),
            "data" | "bin" | "zip" => ("application/octet-stream", false),
            "woff2" => ("font/woff2", false),
            "woff" => ("font/woff", false),
            "png" => ("image/png", false),
            "jpg" | "jpeg" => ("image/jpeg", false),
            "gif" => ("image/gif", false),
            "webp" => ("image/webp", false),
            "ico" => ("image/x-icon", false),
            "svg" => ("image/svg+xml", true),
            _ => return None,
        },
    )
}

async fn asset_path(root: PathBuf, subdir: &str, name: &str) -> Option<PathBuf> {
    if !root.is_absolute() {
        return None;
    }
    let root = fs::canonicalize(root).await.ok()?;
    let base = fs::canonicalize(root.join(subdir)).await.ok()?;
    if !base.starts_with(&root) || (!subdir.is_empty() && base == root) {
        return None;
    }
    let path = fs::canonicalize(base.join(name)).await.ok()?;
    path.starts_with(base).then_some(path)
}

async fn serve(variable: &str, subdir: &str, name: &str, method: Method, pob: bool) -> Response {
    let Some((mime, document)) = asset_type(name) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(root) = std::env::var_os(variable) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(path) = asset_path(root.into(), subdir, name).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(meta) = fs::metadata(&path).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !meta.is_file() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let length = meta.len();
    let body = if method == Method::HEAD {
        Body::empty()
    } else {
        let Ok(file) = fs::File::open(path).await else {
            return StatusCode::NOT_FOUND.into_response();
        };
        stream_file(file.take(length))
    };
    let mut response = Response::builder()
        .header("content-type", mime)
        .header("content-length", length)
        .header("x-content-type-options", "nosniff")
        .header("referrer-policy", "no-referrer")
        .header("cache-control", "public, max-age=300")
        .header("access-control-allow-origin", "*");
    if document {
        let policy = if pob && mime.starts_with("text/html") {
            "sandbox allow-scripts allow-downloads; default-src 'self'; script-src 'self' 'unsafe-inline' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; worker-src 'self' blob:; object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'self'"
        } else {
            "sandbox; default-src 'none'; style-src 'self' 'unsafe-inline'; font-src 'self'; img-src 'self' data:; base-uri 'none'; form-action 'none'; frame-ancestors 'self'"
        };
        response = response.header("content-security-policy", policy);
    }
    response
        .body(body)
        .expect("static response headers are valid")
}

fn stream_file(mut file: tokio::io::Take<fs::File>) -> Body {
    let (sender, receiver) = mpsc::channel::<Result<Bytes, std::io::Error>>(2);
    tokio::spawn(async move {
        let mut buffer = vec![0; 64 * 1024];
        loop {
            let item = match file.read(&mut buffer).await {
                Ok(0) => break,
                Ok(length) => Ok(Bytes::copy_from_slice(&buffer[..length])),
                Err(error) => {
                    let _ = sender.send(Err(error)).await;
                    break;
                }
            };
            if sender.send(item).await.is_err() {
                break;
            }
        }
    });
    Body::from_stream(ReceiverStream::new(receiver))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_asset_types_and_safe_relative_paths_are_allowed() {
        assert_eq!(
            asset_type("runtime/viewer.wasm"),
            Some(("application/wasm", false))
        );
        assert_eq!(
            asset_type("index.html"),
            Some(("text/html; charset=utf-8", true))
        );
        for path in [
            "../other.js",
            "a/.env.json",
            "/secret.json",
            "C:/file.js",
            "a\\test.js",
            "x.js:more.js",
            "script.php",
            "a//b.css",
        ] {
            assert!(asset_type(path).is_none(), "{path}");
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn symlink_cannot_escape_a_mirror_directory() {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().join("poedb");
        fs::create_dir(&base).await.unwrap();
        fs::write(base.join("index.html"), "").await.unwrap();
        fs::write(root.path().join("outside.html"), "")
            .await
            .unwrap();
        std::os::unix::fs::symlink("../outside.html", base.join("escape.html")).unwrap();
        assert!(
            asset_path(root.path().into(), "poedb", "index.html")
                .await
                .is_some()
        );
        assert!(
            asset_path(root.path().into(), "poedb", "escape.html")
                .await
                .is_none()
        );
    }
}
