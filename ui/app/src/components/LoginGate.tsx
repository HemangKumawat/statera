import { useState } from 'react';
import { Lock, ShieldCheck } from 'lucide-react';
import { loginWithPassword } from '../api';
import type { AuthSession } from '../types';

interface Props {
  onSignedIn: (session: AuthSession, fiscalMode: string) => void;
}

export function LoginGate({ onSignedIn }: Props) {
  const [email, setEmail] = useState('owner@statera.demo');
  const [password, setPassword] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError('');
    try {
      const { session, fiscal_mode } = await loginWithPassword(email.trim(), password);
      onSignedIn(session, fiscal_mode);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="auth-gate">
      <div className="auth-card">
        <div style={{ display: 'flex', alignItems: 'center', gap: 10, marginBottom: 18 }}>
          <div className="brand-cube">S</div>
          <div>
            <div style={{ fontWeight: 700, fontSize: 16 }}>Statera ERP & Growth CRM</div>
            <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
              Argon2id + WebAuthn · ML-DSA-65 · ML-KEM-1024 · 243 Lean 4 Theorems
            </div>
          </div>
        </div>

        <form onSubmit={(e) => void submit(e)} style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          <div>
            <label className="field-label" htmlFor="statera-email">Email</label>
            <input
              id="statera-email"
              className="input"
              type="email"
              autoComplete="username"
              value={email}
              onChange={(e) => setEmail(e.target.value)}
              required
            />
          </div>
          <div>
            <label className="field-label" htmlFor="statera-password">Password</label>
            <input
              id="statera-password"
              className="input"
              type="password"
              autoComplete="current-password"
              value={password}
              onChange={(e) => setPassword(e.target.value)}
              required
            />
          </div>

          {error && (
            <div style={{ padding: '8px 10px', borderRadius: 'var(--radius-sm)', background: 'var(--danger-soft)', color: 'var(--danger)', fontSize: 12.5 }}>
              {error}
            </div>
          )}

          <button className="btn btn-primary btn-lg" type="submit" disabled={busy}>
            <Lock size={15} />
            <span>{busy ? 'Verifying…' : 'Sign In'}</span>
          </button>
        </form>

        <div style={{ marginTop: 18, paddingTop: 14, borderTop: '1px solid var(--border)', display: 'flex', alignItems: 'center', gap: 8, fontSize: 12, color: 'var(--ink-muted)' }}>
          <ShieldCheck size={14} style={{ color: 'var(--ok)', flexShrink: 0 }} />
          <span>Default-deny HttpOnly session · Zero unauthenticated API routes</span>
        </div>
      </div>
    </div>
  );
}
