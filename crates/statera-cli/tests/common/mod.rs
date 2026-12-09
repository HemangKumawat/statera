//! Shared helpers for Phase 0 integration tests.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use serde_json::{Value, json};
use tower::ServiceExt;

static NEXT_TMP: AtomicU64 = AtomicU64::new(1);

pub(crate) struct TempWorkspace {
    pub(crate) dir: PathBuf,
    pub(crate) db_path: PathBuf,
    pub(crate) vault_dir: PathBuf,
}

impl TempWorkspace {
    pub(crate) fn new(tag: &str) -> Self {
        let n = NEXT_TMP.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "statera-p0-{tag}-{}-{n}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        let db_path = dir.join("statera.db");
        let vault_dir = dir.join("vault");
        fs::create_dir_all(&vault_dir).expect("create vault dir");
        Self {
            dir,
            db_path,
            vault_dir,
        }
    }
}

impl Drop for TempWorkspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

pub(crate) async fn send_req(
    app: &Router,
    method: Method,
    uri: &str,
    headers: &[(&str, &str)],
    body: Option<Value>,
) -> (StatusCode, String, Vec<String>) {
    let mut hdrs = headers.to_vec();
    let payload = match body {
        Some(v) => {
            hdrs.push(("content-type", "application/json"));
            v.to_string().into_bytes()
        }
        None => Vec::new(),
    };
    let (status, bytes, set_cookies) = send_raw_req_with_cookies(app, method, uri, &hdrs, payload).await;
    (status, String::from_utf8_lossy(&bytes).into_owned(), set_cookies)
}

pub(crate) async fn send_raw_req_with_cookies(
    app: &Router,
    method: Method,
    uri: &str,
    headers: &[(&str, &str)],
    body: Vec<u8>,
) -> (StatusCode, Vec<u8>, Vec<String>) {
    let mut builder = Request::builder().method(method).uri(uri);
    for (k, v) in headers {
        builder = builder.header(*k, *v);
    }
    let req = builder.body(Body::from(body)).expect("build raw request");
    let resp = app.clone().oneshot(req).await.expect("oneshot request");
    let status = resp.status();
    let set_cookies: Vec<String> = resp
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|hv| hv.to_str().ok().map(str::to_owned))
        .collect();
    let bytes = to_bytes(resp.into_body(), 8 * 1024 * 1024)
        .await
        .expect("read body");
    (status, bytes.to_vec(), set_cookies)
}

pub(crate) async fn login_cookie(
    app: &Router,
    email: &str,
    password: &str,
    company_id: Option<u64>,
) -> String {
    let (status, body, cookies) = send_req(
        app,
        Method::POST,
        "/api/v3/auth/login",
        &[],
        Some(json!({ "email": email, "password": password, "company_id": company_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "login failed: {body}");
    cookies
        .into_iter()
        .find_map(|c| c.split(';').next().map(str::to_owned))
        .expect("HttpOnly session cookie")
}

