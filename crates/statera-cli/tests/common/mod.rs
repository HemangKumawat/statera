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
    let (st_opt, opt_body, _) = send_req(
        app,
        Method::POST,
        "/api/v3/auth/passkey/login/options",
        &[("host", "statera.local")],
        Some(json!({ "email": email })),
    )
    .await;
    assert_eq!(st_opt, StatusCode::OK, "passkey login options failed: {opt_body}");
    let opt_v: Value = serde_json::from_str(&opt_body).expect("options json");
    let challenge = opt_v["challenge_b64url"].as_str().expect("challenge");
    let origin = "https://statera.local";
    let rp_id = "statera.local";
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

    let (status, body, cookies) = send_req(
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
    )
    .await;
    assert_eq!(status, StatusCode::OK, "passkey login verify failed: {body}");
    cookies
        .into_iter()
        .find_map(|c| c.split(';').next().map(str::to_owned))
        .expect("HttpOnly session cookie")
}

