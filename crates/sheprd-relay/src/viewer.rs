//! Public static landing page. No handler receives a fragment or talks to a route.
use axum::{Router, http::StatusCode, response::IntoResponse, routing::get};

const POLICY: &str = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'; connect-src 'self'; style-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'";

/// The landing page, as [`router`] serves it at `/share/`.
pub(crate) const INDEX: &str = include_str!("viewer/assets/index.html");
/// The tag a landing page for a shared session with a card replaces.
const SMALL_CARD: &str = r#"<meta name="twitter:card" content="summary">"#;

/// The landing page for a link whose card is gone, or was never published.
pub(crate) fn with_card_absent() -> axum::response::Response {
    page(INDEX.to_owned())
}

/// The landing page for a link whose share published a card at `image`, an
/// absolute URL: the same page, telling link previewers to show the card.
/// `image` must need no HTML escaping, as a relay's own URL does.
/// Intentionally omits `og:url` so previewers never canonicalize away the
/// link's `#fragment` secret.
pub(crate) fn with_card(image: &str) -> axum::response::Response {
    let tags = format!(
        r#"<meta name="twitter:card" content="summary_large_image">
  <meta name="twitter:image" content="{image}">
  <meta name="twitter:image:alt" content="Preview of a shared Sheprd conversation">
  <meta property="og:image" content="{image}">
  <meta property="og:image:secure_url" content="{image}">
  <meta property="og:image:type" content="image/png">
  <meta property="og:image:width" content="1200">
  <meta property="og:image:height" content="630">
  <meta property="og:image:alt" content="Preview of a shared Sheprd conversation">"#
    );
    page(INDEX.replacen(SMALL_CARD, &tags, 1))
}

/// An HTML page with the landing page's headers.
fn page(html: String) -> axum::response::Response {
    (
        StatusCode::OK,
        [
            ("content-type", "text/html; charset=utf-8"),
            ("content-security-policy", POLICY),
            ("cache-control", "no-store"),
            ("referrer-policy", "no-referrer"),
            ("x-frame-options", "DENY"),
            ("x-content-type-options", "nosniff"),
            ("x-robots-tag", "noindex, nofollow"),
        ],
        html,
    )
        .into_response()
}

/// Redirects `/share` (without a trailing slash) to `share/` so relative
/// asset URLs resolve under `/share/` and browsers preserve the `#fragment`
/// secret across the redirect. A relative `Location` keeps any reverse-proxy
/// path prefix intact.
async fn redirect_to_slash() -> axum::response::Response {
    (
        StatusCode::TEMPORARY_REDIRECT,
        [
            ("location", "share/"),
            ("cache-control", "no-store"),
            ("referrer-policy", "no-referrer"),
            ("x-content-type-options", "nosniff"),
            ("x-robots-tag", "noindex, nofollow"),
        ],
    )
        .into_response()
}

pub(super) fn router() -> Router {
    macro_rules! assets {
        ($($path:literal => ($file:literal, $mime:literal)),+) => {
            Router::new()$(.route($path, get(|| async {
                (StatusCode::OK, [
                    ("content-type", $mime),
                    ("content-security-policy", POLICY),
                    ("cache-control", "no-store"),
                    ("referrer-policy", "no-referrer"),
                    ("x-frame-options", "DENY"),
                    ("x-content-type-options", "nosniff"),
                    ("x-robots-tag", "noindex, nofollow"),
                ], include_bytes!(concat!("viewer/assets/", $file)).as_slice()).into_response()
            })))+
        }
    }
    assets!(
        "/share/" => ("index.html", "text/html; charset=utf-8"),
        "/share/viewer.js" => ("viewer.js", "text/javascript"),
        "/share/rich.js" => ("rich.js", "text/javascript"),
        "/share/viewer.css" => ("viewer.css", "text/css"),
        "/share/worker.js" => ("worker.js", "text/javascript"),
        "/share/guest.js" => ("guest.js", "text/javascript"),
        "/share/guest_bg.wasm" => ("guest_bg.wasm", "application/wasm")
    )
    .route("/share", get(redirect_to_slash))
}
