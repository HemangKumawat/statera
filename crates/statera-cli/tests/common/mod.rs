//! Shared helpers for Phase 0 integration tests.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::{Method, Request, StatusCode, header};
use serde_json::{Value, json};
use std::net::SocketAddr;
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

pub(crate) async fn send_req_with_peer(
    app: &Router,
    method: Method,
    uri: &str,
    headers: &[(&str, &str)],
    body: Option<Value>,
    peer: Option<SocketAddr>,
) -> (StatusCode, String, Vec<String>) {
    let mut hdrs = headers.to_vec();
    let payload = match body {
        Some(v) => {
            hdrs.push(("content-type", "application/json"));
            v.to_string().into_bytes()
        }
        None => Vec::new(),
    };
    let (status, bytes, set_cookies) = match peer {
        Some(addr) => send_raw_req_with_cookies_peer(app, method, uri, &hdrs, payload, Some(addr)).await,
        None => send_raw_req_with_cookies(app, method, uri, &hdrs, payload).await,
    };
    (status, String::from_utf8_lossy(&bytes).into_owned(), set_cookies)
}

pub(crate) async fn send_req(
    app: &Router,
    method: Method,
    uri: &str,
    headers: &[(&str, &str)],
    body: Option<Value>,
) -> (StatusCode, String, Vec<String>) {
    send_req_with_peer(app, method, uri, headers, body, None).await
}

pub(crate) async fn send_raw_req_with_cookies(
    app: &Router,
    method: Method,
    uri: &str,
    headers: &[(&str, &str)],
    body: Vec<u8>,
) -> (StatusCode, Vec<u8>, Vec<String>) {
    send_raw_req_with_cookies_peer(app, method, uri, headers, body, None).await
}

pub(crate) async fn send_raw_req_with_cookies_peer(
    app: &Router,
    method: Method,
    uri: &str,
    headers: &[(&str, &str)],
    body: Vec<u8>,
    peer: Option<SocketAddr>,
) -> (StatusCode, Vec<u8>, Vec<String>) {
    let mut builder = Request::builder().method(method.clone()).uri(uri);
    let mut has_cookie = false;
    let mut has_csrf_hdr = false;
    let mut host_hdr_val: Option<&str> = None;
    for (k, v) in headers {
        if k.eq_ignore_ascii_case("cookie") { has_cookie = true; }
        if k.eq_ignore_ascii_case("host") { host_hdr_val = Some(*v); }
        if k.eq_ignore_ascii_case("origin") || k.eq_ignore_ascii_case("referer") || k.eq_ignore_ascii_case("sec-fetch-site") {
            has_csrf_hdr = true;
        }
        builder = builder.header(*k, *v);
    }
    let default_loopback = has_cookie && !has_csrf_hdr && !matches!(method, Method::GET | Method::HEAD | Method::OPTIONS);
    if default_loopback {
        let def_origin = match host_hdr_val {
            Some(h) if !h.starts_with("localhost") && !h.starts_with("127.0.0.1") => format!("https://{h}"),
            Some(h) => format!("http://{h}"),
            None => "http://localhost".to_owned(),
        };
        builder = builder.header("sec-fetch-site", "same-origin").header("origin", def_origin);
        if host_hdr_val.is_none() {
            builder = builder.header("host", "localhost");
        }
    }
    let mut req = builder.body(Body::from(body)).expect("build raw request");
    let effective_peer = peer.or_else(|| default_loopback.then(|| "127.0.0.1:42000".parse().expect("loopback")));
    if let Some(addr) = effective_peer {
        req.extensions_mut().insert(ConnectInfo(statera_cli::web::tls::PeerAddr(addr)));
    }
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

/// Authenticate using a real cryptographic `Ed25519` `WebAuthn` passkey assertion against
/// `/api/v3/auth/passkey/login/{options,verify}` (works in both `DeProd` and `DevSandbox`).
pub(crate) async fn passkey_login_cookie(
    app: &Router,
    db_path: &std::path::Path,
    email: &str,
    company_id: Option<u64>,
) -> String {
    use aws_lc_rs::digest::{SHA256, digest};
    use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair as _};
    use statera_pqc::WebAuthnAlg;
    use statera_store::db::StateraDb;

    let kp = Ed25519KeyPair::generate().expect("ed25519 test passkey");
    let n = NEXT_TMP.fetch_add(1, Ordering::Relaxed);
    let cred_id = format!("test-pk-{}-{n}", std::process::id());
    {
        let mut db = StateraDb::open(db_path).expect("open db for test passkey");
        let user = db
            .get_auth_user_by_email(email)
            .expect("lookup user")
            .expect("user exists");
        db.enroll_webauthn_passkey(
            user.default_company_id,
            email,
            &cred_id,
            "Test Ed25519 Passkey",
            user.role,
            WebAuthnAlg::EdDsa,
            &hex::encode(kp.public_key().as_ref()),
        )
        .expect("enroll test passkey");
    }
    let loopback = Some(SocketAddr::from(([127, 0, 0, 1], 49152)));
    let origin = "http://localhost";
    let rp_id = "localhost";
    let (st_opt, opt_body, _) = send_req_with_peer(
        app,
        Method::POST,
        "/api/v3/auth/passkey/login/options",
        &[("origin", origin), ("host", rp_id)],
        Some(json!({ "email": email })),
        loopback,
    )
    .await;
    assert_eq!(st_opt, StatusCode::OK, "passkey login options failed: {opt_body}");
    let opt_v: Value = serde_json::from_str(&opt_body).expect("options json");
    let challenge = opt_v["challenge_b64url"].as_str().expect("challenge");
    let client_data = json!({
        "type": "webauthn.get",
        "challenge": challenge,
        "origin": origin
    })
    .to_string();
    let mut auth_data = Vec::with_capacity(37);
    auth_data.extend_from_slice(digest(&SHA256, rp_id.as_bytes()).as_ref());
    auth_data.push(0x05);
    auth_data.extend_from_slice(&1_u32.to_be_bytes());
    let mut signed_msg = auth_data.clone();
    signed_msg.extend_from_slice(digest(&SHA256, client_data.as_bytes()).as_ref());
    let sig = kp.sign(&signed_msg);

    let (status, body, cookies) = send_req_with_peer(
        app,
        Method::POST,
        "/api/v3/auth/passkey/login/verify",
        &[("origin", origin), ("host", rp_id)],
        Some(json!({
            "challenge_b64url": challenge,
            "credential_id": cred_id,
            "origin": origin,
            "rp_id": rp_id,
            "authenticator_data_hex": hex::encode(auth_data),
            "client_data_json_utf8": client_data,
            "signature_hex": hex::encode(sig.as_ref()),
            "company_id": company_id,
        })),
        loopback,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "passkey login verify failed: {body}");
    cookies
        .into_iter()
        .find_map(|c| c.split(';').next().map(str::to_owned))
        .expect("HttpOnly session cookie")
}

