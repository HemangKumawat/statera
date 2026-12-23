import type { AuthSession, RoleKey } from './types';
import { postJson } from './api';

export interface SandboxDemoAccount {
  email: string;
  display_name: string;
  role: RoleKey;
  allowed_venues: string[];
  passkey_count: number;
}

export interface AuthPolicyResponse {
  ok: boolean;
  passkey_only: boolean;
  auto_sealed?: boolean;
  master_passkeys?: number;
  seal_mode?: 'open_kitchen' | 'sealed';
  allow_synced_passkeys: boolean;
  rp_name: string;
  fiscal_mode: string;
  lean_theorems?: number;
  sandbox_accounts: SandboxDemoAccount[];
  google_sso_enabled?: boolean;
  google_sso_only?: boolean;
  google_sso_domain?: string | null;
  google_sso_start_url?: string | null;
}

export function b64urlToBytes(b64url: string): Uint8Array<ArrayBuffer> {
  const padded = b64url.replace(/-/g, '+').replace(/_/g, '/') + '='.repeat((4 - (b64url.length % 4)) % 4);
  const bin = atob(padded);
  const buf = new ArrayBuffer(bin.length);
  const out = new Uint8Array(buf);
  for (let i = 0; i < bin.length; i += 1) {
    out[i] = bin.charCodeAt(i);
  }
  return out;
}

export function bytesToB64url(buf: ArrayBuffer | Uint8Array): string {
  const bytes = buf instanceof Uint8Array ? buf : new Uint8Array(buf);
  let bin = '';
  for (let i = 0; i < bytes.length; i += 1) {
    bin += String.fromCharCode(bytes[i]);
  }
  return btoa(bin).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}

export function bytesToHex(buf: ArrayBuffer | Uint8Array): string {
  const bytes = buf instanceof Uint8Array ? buf : new Uint8Array(buf);
  return Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
}

export function utf8ToBytes(text: string): Uint8Array<ArrayBuffer> {
  const enc = new TextEncoder().encode(text);
  const buf = new ArrayBuffer(enc.byteLength);
  const out = new Uint8Array(buf);
  out.set(enc);
  return out;
}

export function browserSupportsWebAuthn(): boolean {
  return (
    typeof window !== 'undefined' &&
    window.isSecureContext &&
    typeof navigator !== 'undefined' &&
    typeof navigator.credentials !== 'undefined' &&
    typeof PublicKeyCredential !== 'undefined'
  );
}

export async function fetchAuthPolicy(): Promise<AuthPolicyResponse> {
  const res = await fetch('/api/v3/auth/policy', { credentials: 'same-origin' });
  if (!res.ok) throw new Error(`Auth policy check failed (${res.status})`);
  return res.json() as Promise<AuthPolicyResponse>;
}

/** Open-Kitchen password sign-in (only accepted by server while master_passkeys == 0 outside de_prod). */
export async function signInWithPassword(
  email: string,
  password: string
): Promise<{ session: AuthSession; fiscal_mode: string }> {
  const res = await fetch('/api/v3/auth/login', {
    method: 'POST',
    credentials: 'same-origin',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ email: email.trim(), password }),
  });
  const out = (await res.json().catch(() => ({}))) as {
    ok?: boolean;
    error?: string;
    session?: AuthSession;
    fiscal_mode?: string;
  };
  if (!res.ok || out.ok === false || !out.session) {
    throw new Error(out.error ?? 'Sign-in refused');
  }
  return { session: out.session, fiscal_mode: out.fiscal_mode ?? 'de_prod' };
}

/** Real FIDO2/WebAuthn Passkey Sign-In (`navigator.credentials.get`). */
export async function signInWithPasskey(
  email?: string
): Promise<{ session: AuthSession; fiscal_mode: string }> {
  if (!browserSupportsWebAuthn()) {
    throw new Error(
      'Native browser Passkeys require HTTPS or localhost (window.isSecureContext). Open this workspace over HTTPS or localhost.'
    );
  }
  const optRes = await fetch('/api/v3/auth/passkey/login/options', {
    method: 'POST',
    credentials: 'same-origin',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ email: email?.trim() || null }),
  });
  const opt = (await optRes.json()) as {
    ok?: boolean;
    error?: string;
    challenge_b64url: string;
    rp_id: string;
    allow_credentials: string[];
    timeout_ms?: number;
  };
  if (!optRes.ok || opt.ok === false) {
    throw new Error(opt.error ?? 'Failed to start passkey challenge');
  }

  const allowCredentials: PublicKeyCredentialDescriptor[] = (opt.allow_credentials ?? []).map((id) => ({
    type: 'public-key',
    id: b64urlToBytes(id),
  }));

  const cred = (await navigator.credentials.get({
    publicKey: {
      challenge: b64urlToBytes(opt.challenge_b64url),
      rpId: opt.rp_id,
      timeout: opt.timeout_ms ?? 60_000,
      userVerification: 'required',
      ...(allowCredentials.length > 0 ? { allowCredentials } : {}),
    },
  })) as PublicKeyCredential | null;

  if (!cred) {
    throw new Error('Passkey authentication was cancelled.');
  }
  const resp = cred.response as AuthenticatorAssertionResponse;
  const clientDataUtf8 = new TextDecoder().decode(resp.clientDataJSON);

  const verRes = await fetch('/api/v3/auth/passkey/login/verify', {
    method: 'POST',
    credentials: 'same-origin',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      challenge_b64url: opt.challenge_b64url,
      credential_id: cred.id,
      origin: window.location.origin,
      rp_id: opt.rp_id,
      authenticator_data_hex: bytesToHex(resp.authenticatorData),
      client_data_json_utf8: clientDataUtf8,
      signature_hex: bytesToHex(resp.signature),
    }),
  });
  const ver = (await verRes.json().catch(() => ({}))) as Record<string, unknown>;
  if (!verRes.ok || ver.ok === false) {
    throw new Error(String(ver.error ?? `Passkey verification failed (${verRes.status})`));
  }
  return {
    session: ver.session as AuthSession,
    fiscal_mode: String(ver.fiscal_mode ?? 'de_prod'),
  };
}

/** Real FIDO2/WebAuthn Passkey Enrollment from a single-use Owner QR invite (`navigator.credentials.create`). */
export async function enrollPasskeyWithInvite(
  inviteToken: string,
  label: string
): Promise<{ session: AuthSession; fiscal_mode: string }> {
  if (!browserSupportsWebAuthn()) {
    throw new Error(
      'Native Passkey enrollment requires HTTPS or localhost. Open this QR link over HTTPS (e.g. Tailscale HTTPS or your domain).'
    );
  }
  const optRes = await fetch('/api/v3/auth/passkey/register/options', {
    method: 'POST',
    credentials: 'same-origin',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ invite_token: inviteToken.trim() }),
  });
  const opt = (await optRes.json()) as {
    ok?: boolean;
    error?: string;
    challenge_b64url: string;
    rp_id: string;
    rp_name: string;
    user: { id_utf8: string; name: string; display_name: string };
    timeout_ms?: number;
  };
  if (!optRes.ok || opt.ok === false) {
    throw new Error(opt.error ?? 'Invite link is invalid or expired');
  }

  const cred = (await navigator.credentials.create({
    publicKey: {
      challenge: b64urlToBytes(opt.challenge_b64url),
      rp: { id: opt.rp_id, name: opt.rp_name || 'Statera' },
      user: {
        id: utf8ToBytes(opt.user.id_utf8),
        name: opt.user.name,
        displayName: opt.user.display_name,
      },
      pubKeyCredParams: [
        { type: 'public-key', alg: -7 },
        { type: 'public-key', alg: -8 },
      ],
      authenticatorSelection: {
        residentKey: 'preferred',
        userVerification: 'required',
      },
      timeout: opt.timeout_ms ?? 60_000,
      attestation: 'none',
    },
  })) as PublicKeyCredential | null;

  if (!cred) {
    throw new Error('Passkey creation was cancelled.');
  }
  const resp = cred.response as AuthenticatorAttestationResponse;
  const pubKeyBuf = resp.getPublicKey?.();
  const authDataBuf = resp.getAuthenticatorData?.();
  const coseAlg = resp.getPublicKeyAlgorithm?.() ?? -7;
  if (!pubKeyBuf || !authDataBuf) {
    throw new Error('Browser did not expose WebAuthn Level 2 public key metadata (update Chrome/Safari/Firefox).');
  }
  const clientDataUtf8 = new TextDecoder().decode(resp.clientDataJSON);

  const verRes = await fetch('/api/v3/auth/passkey/register/verify', {
    method: 'POST',
    credentials: 'same-origin',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      invite_token: inviteToken.trim(),
      challenge_b64url: opt.challenge_b64url,
      credential_id: cred.id,
      label: label.trim(),
      device_hint: navigator.platform || 'Passkey Device',
      origin: window.location.origin,
      rp_id: opt.rp_id,
      client_data_json_utf8: clientDataUtf8,
      authenticator_data_hex: bytesToHex(authDataBuf),
      public_key_hex: bytesToHex(pubKeyBuf),
      cose_alg: coseAlg,
    }),
  });
  const ver = (await verRes.json().catch(() => ({}))) as Record<string, unknown>;
  if (!verRes.ok || ver.ok === false) {
    throw new Error(String(ver.error ?? `Passkey enrollment failed (${verRes.status})`));
  }
  return {
    session: ver.session as AuthSession,
    fiscal_mode: String(ver.fiscal_mode ?? 'de_prod'),
  };
}

/** Strictly `dev_sandbox` ONLY: real server-verified Ed25519 WebAuthn assertion for non-HTTPS preview IPs. */
export async function signInWithSandboxPasskey(
  email: string
): Promise<{ session: AuthSession; fiscal_mode: string }> {
  const res = await fetch('/api/v3/auth/sandbox/passkey-login', {
    method: 'POST',
    credentials: 'same-origin',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ email }),
  });
  const data = (await res.json().catch(() => ({}))) as Record<string, unknown>;
  if (!res.ok || data.ok === false) {
    throw new Error(String(data.error ?? `Sandbox passkey login failed (${res.status})`));
  }
  return {
    session: data.session as AuthSession,
    fiscal_mode: String(data.fiscal_mode ?? 'de_prod'),
  };
}

/** Mint a single-use Passkey (WebAuthn) step-up token bound to a sensitive action. */
export async function requestPasskeyStepupToken(params: {
  action: string;
  payload_hash?: string;
  remote_host_id?: number;
  remote_action?: string;
  sepa_msg_id?: string;
  sepa_iban?: string;
  sepa_amount_minor?: number;
  sepa_vop_status?: string;
  sepa_allow_close_match_override?: boolean;
  contact_id?: number;
  hard_delete?: boolean;
  legal_hold?: boolean;
  as_of_date?: string;
  release_id?: number;
  pre_backup_verified?: boolean;
  owner_override?: boolean;
  ota_channel?: string;
  ota_update_hold?: boolean;
  ota_rollout_ring?: number;
  ota_feed_url?: string;
  ota_auto_apply_security?: boolean;
  ota_auto_apply_kev_immediately?: boolean;
  ota_maintenance_window_start?: string;
  ota_maintenance_window_end?: string;
  ota_health_watchdog_sec?: number;
  passkey_only?: boolean;
  allow_synced_passkeys?: boolean;
  filing_id?: number;
  target_ref?: string;
  rulepack_url?: string;
  rulepack_sig_url?: string;
}): Promise<string> {
  if (!browserSupportsWebAuthn()) {
    throw new Error('Passkey step-up requires HTTPS or localhost; use your 6-digit authenticator code instead.');
  }
  const ch = await postJson<{
    ok?: boolean; error?: string; challenge_b64url?: string; rp_id?: string; allow_credentials?: string[];
  }>('/api/v3/auth/webauthn/challenge', params);
  if (ch.ok === false || !ch.challenge_b64url) {
    throw new Error(ch.error ?? 'Failed to start passkey step-up challenge');
  }
  const rpId = ch.rp_id || window.location.hostname;
  const allowCredentials: PublicKeyCredentialDescriptor[] | undefined =
    ch.allow_credentials && ch.allow_credentials.length > 0
      ? ch.allow_credentials.map((id) => ({ id: b64urlToBytes(id), type: 'public-key' }))
      : undefined;
  const cred = (await navigator.credentials.get({
    publicKey: {
      challenge: b64urlToBytes(ch.challenge_b64url),
      rpId,
      allowCredentials,
      timeout: 60_000,
      userVerification: 'required',
    },
  })) as PublicKeyCredential | null;
  if (!cred) throw new Error('Passkey verification was cancelled.');
  const resp = cred.response as AuthenticatorAssertionResponse;
  const ver = await postJson<{ ok?: boolean; error?: string; stepup_token?: string }>(
    '/api/v3/auth/webauthn/verify',
    {
      challenge_b64url: ch.challenge_b64url,
      credential_id: cred.id,
      origin: window.location.origin,
      rp_id: rpId,
      authenticator_data_hex: bytesToHex(resp.authenticatorData),
      client_data_json_utf8: new TextDecoder().decode(resp.clientDataJSON),
      signature_hex: bytesToHex(resp.signature),
    },
  );
  if (ver.ok === false || !ver.stepup_token) {
    throw new Error(ver.error ?? 'Passkey step-up verification failed');
  }
  return ver.stepup_token;
}
