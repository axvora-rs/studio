//! Axum HTTP layer: routes, security headers, body limits, origin checks.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Router, middleware};
use tower::ServiceBuilder;

use crate::config_edit::{EditOutcome, process_post};
use crate::constants::{CSP, FORM, HTML, MAX_EDIT_BYTES, MAX_PAGE_BYTES};
use crate::dispatch::dispatch;
use crate::origin::check_request_origin;
use crate::render::{render_edit_outcome, render_error_page};
use crate::workbench::Workbench;

#[derive(Clone)]
pub struct AppState {
    pub workbench: Arc<Workbench>,
}

pub fn app(workbench: Workbench) -> Router {
    let state = AppState {
        workbench: Arc::new(workbench),
    };
    Router::new()
        .route("/", get(handle_get))
        .route("/doctor", get(handle_get))
        .route("/config", get(handle_get).post(handle_config_post))
        .route("/new", get(handle_get))
        .route("/commands", get(handle_get))
        .route("/api/doctor", get(handle_get))
        .route("/healthz", get(handle_get))
        .fallback(handle_fallback)
        .layer(
            ServiceBuilder::new()
                .layer(middleware::from_fn(reject_oversized_post))
                .layer(middleware::from_fn(security_headers))
                .layer(DefaultBodyLimit::max(MAX_EDIT_BYTES)),
        )
        .with_state(state)
}

async fn reject_oversized_post(req: Request, next: middleware::Next) -> Response {
    // Match the Python handler: body limits apply only to POST /config.
    if req.method() == Method::POST
        && req.uri().path() == "/config"
        && let Some(response) = precheck_body_headers(req.headers())
    {
        return response;
    }
    next.run(req).await
}

async fn security_headers(req: Request, next: middleware::Next) -> Response {
    let mut response = next.run(req).await;
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    if let Ok(value) = HeaderValue::from_str(CSP) {
        headers.insert(header::CONTENT_SECURITY_POLICY, value);
    }
    response
}

async fn handle_get(State(state): State<AppState>, req: Request) -> Response {
    let path = req.uri().path();
    let path = if path.is_empty() { "/" } else { path };

    if path == "/config"
        && let Some(err) = check_request_origin(host_header(req.headers()), None)
    {
        return html_error(StatusCode::FORBIDDEN, "Request origin rejected", &err);
    }

    let workbench = state.workbench.clone();
    let path_owned = path.to_owned();
    let result =
        tokio::task::spawn_blocking(move || dispatch(workbench.as_ref(), &path_owned)).await;

    match result {
        Ok(resp) => {
            if resp.body.len() > MAX_PAGE_BYTES {
                return html_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Response too large",
                    "The response exceeded the page limit.",
                );
            }
            let status =
                StatusCode::from_u16(resp.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
            build_response(status, resp.content_type, resp.body)
        }
        Err(err) => html_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Internal error",
            &format!("JoinError: {err}"),
        ),
    }
}

async fn handle_config_post(State(state): State<AppState>, req: Request) -> Response {
    let headers = req.headers().clone();
    let body = match axum::body::to_bytes(req.into_body(), MAX_EDIT_BYTES).await {
        Ok(bytes) => bytes,
        Err(_) => {
            return html_error(
                StatusCode::PAYLOAD_TOO_LARGE,
                "Edit too large",
                &format!("The request body exceeds the {MAX_EDIT_BYTES}-byte limit."),
            );
        }
    };

    let workbench = state.workbench.clone();
    let outcome = tokio::task::spawn_blocking(move || {
        process_post(
            workbench.as_ref(),
            "/config",
            header_str(&headers, header::HOST),
            header_str(&headers, header::ORIGIN),
            header_str(&headers, header::CONTENT_TYPE),
            &body,
        )
    })
    .await;

    match outcome {
        Ok(outcome) => outcome_response(outcome),
        Err(err) => html_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Internal error",
            &format!("JoinError: {err}"),
        ),
    }
}

async fn handle_fallback(State(state): State<AppState>, req: Request) -> Response {
    match *req.method() {
        Method::GET | Method::HEAD => handle_get(State(state), req).await,
        Method::POST => {
            let path = req.uri().path();
            if path == "/config" {
                return handle_config_post(State(state), req).await;
            }
            method_not_allowed()
        }
        _ => method_not_allowed(),
    }
}

fn precheck_body_headers(headers: &HeaderMap) -> Option<Response> {
    if headers.get(header::TRANSFER_ENCODING).is_some() {
        return Some(close_after(html_error(
            StatusCode::BAD_REQUEST,
            "Bad Request",
            "Chunked request bodies are not supported.",
        )));
    }
    let Some(raw_length) = headers.get(header::CONTENT_LENGTH) else {
        return Some(close_after(html_error(
            StatusCode::LENGTH_REQUIRED,
            "Length Required",
            "A Content-Length header is required.",
        )));
    };
    let Ok(raw) = raw_length.to_str() else {
        return Some(close_after(html_error(
            StatusCode::BAD_REQUEST,
            "Bad Request",
            "The Content-Length header is not a number.",
        )));
    };
    let Ok(length) = raw.parse::<i64>() else {
        return Some(close_after(html_error(
            StatusCode::BAD_REQUEST,
            "Bad Request",
            "The Content-Length header is not a number.",
        )));
    };
    if length < 0 {
        return Some(close_after(html_error(
            StatusCode::BAD_REQUEST,
            "Bad Request",
            "The Content-Length header is negative.",
        )));
    }
    if length as usize > MAX_EDIT_BYTES {
        return Some(close_after(html_error(
            StatusCode::PAYLOAD_TOO_LARGE,
            "Payload Too Large",
            &format!("The request body exceeds the {MAX_EDIT_BYTES}-byte limit."),
        )));
    }
    let _ = FORM; // documented content-type checked in process_post
    None
}

fn close_after(mut response: Response) -> Response {
    response
        .headers_mut()
        .insert(header::CONNECTION, HeaderValue::from_static("close"));
    response
}

fn outcome_response(outcome: EditOutcome) -> Response {
    let body = render_edit_outcome(&outcome);
    let status = StatusCode::from_u16(outcome.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    build_response(status, HTML, body.into_bytes())
}

fn method_not_allowed() -> Response {
    let body = render_error_page(
        "Method not allowed",
        "This workbench is read-only; use GET.",
    );
    let mut response = build_response(StatusCode::METHOD_NOT_ALLOWED, HTML, body.into_bytes());
    response
        .headers_mut()
        .insert(header::ALLOW, HeaderValue::from_static("GET, HEAD"));
    response
}

fn html_error(status: StatusCode, title: &str, message: &str) -> Response {
    let phrase = status.canonical_reason().unwrap_or(title);
    let body = render_error_page(phrase, message);
    build_response(status, HTML, body.into_bytes())
}

fn build_response(status: StatusCode, content_type: &str, body: Vec<u8>) -> Response {
    let mut builder = Response::builder().status(status);
    if let Ok(ct) = HeaderValue::from_str(content_type) {
        builder = builder.header(header::CONTENT_TYPE, ct);
    }
    builder = builder.header(header::CONTENT_LENGTH, body.len());
    builder
        .body(Body::from(body))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

fn host_header(headers: &HeaderMap) -> Option<&str> {
    header_str(headers, header::HOST)
}

fn header_str(headers: &HeaderMap, name: header::HeaderName) -> Option<&str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}
