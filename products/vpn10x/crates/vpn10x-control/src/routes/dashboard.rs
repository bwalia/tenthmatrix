//! The administration dashboard at `/admin`: three static files, compiled in.
//!
//! The page holds nothing secret and needs no sign-in to load; everything it
//! shows comes from `/api/v1`, which checks every request.

use axum::{http::header, response::IntoResponse};

/// Scripts and styles only from this origin and never inline, so text that
/// reached the page as markup still could not run.
const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; \
                   base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

fn file(content_type: &'static str, body: &'static str) -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, content_type),
            (header::CONTENT_SECURITY_POLICY, CSP),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::REFERRER_POLICY, "no-referrer"),
            // The three must match each other, so none may be stale.
            (header::CACHE_CONTROL, "no-cache"),
        ],
        body,
    )
}

pub async fn page() -> impl IntoResponse {
    file(
        "text/html; charset=utf-8",
        include_str!("../../dashboard/index.html"),
    )
}

pub async fn script() -> impl IntoResponse {
    file(
        "text/javascript; charset=utf-8",
        include_str!("../../dashboard/app.js"),
    )
}

pub async fn view() -> impl IntoResponse {
    file(
        "text/javascript; charset=utf-8",
        include_str!("../../dashboard/view.js"),
    )
}

pub async fn style() -> impl IntoResponse {
    file(
        "text/css; charset=utf-8",
        include_str!("../../dashboard/app.css"),
    )
}
