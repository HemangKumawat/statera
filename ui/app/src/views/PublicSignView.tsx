import { useEffect, useState } from 'react';
import { CheckCircle2, FileSignature, ShieldCheck } from 'lucide-react';
import type { SignRequest, SignTemplate } from '../types';
import { fmtDateTime, postJson } from '../api';

interface Props {
  token: string;
}

export function PublicSignView({ token }: Props) {
  const [req, setReq] = useState<SignRequest | null>(null);
  const [tmpl, setTmpl] = useState<SignTemplate | null>(null);
  const [error, setError] = useState('');
  const [signerName, setSignerName] = useState('');
  const [signature, setSignature] = useState('');
  const [agreed, setAgreed] = useState(false);
  const [submitting, setSubmitting] = useState(false);

  useEffect(() => {
    void fetch(`/api/v2/public/sign/${encodeURIComponent(token)}`)
      .then((r) => r.json())
      .then((data: { ok?: boolean; error?: string; request?: SignRequest; template?: SignTemplate }) => {
        if (!data.ok || !data.request || !data.template) {
          setError(data.error ?? 'Signing link not found');
          return;
        }
        setReq(data.request);
        setTmpl(data.template);
        setSignerName(data.request.signer_name);
        setSignature(data.request.signature_text || data.request.signer_name);
      })
      .catch((e) => setError(String(e)));
  }, [token]);

  const handleSign = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!agreed || !signerName.trim() || !signature.trim()) return;
    setSubmitting(true);
    try {
      const res = await postJson<{ request: SignRequest }>(`/api/v2/public/sign/${encodeURIComponent(token)}/complete`, {
        signer_name: signerName.trim(),
        signature_text: signature.trim(),
      });
      setReq(res.request);
    } catch (err) {
      setError(String(err));
    } finally {
      setSubmitting(false);
    }
  };

  if (error) {
    return (
      <div style={{ maxWidth: 640, margin: '48px auto', padding: 20 }}>
        <div className="card card-pad">
          <h2>Signing link unavailable</h2>
          <p style={{ color: 'var(--ink-muted)' }}>{error}</p>
        </div>
      </div>
    );
  }

  if (!req || !tmpl) {
    return (
      <div style={{ maxWidth: 720, margin: '48px auto', padding: 20 }}>
        <div className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          <div className="skeleton" style={{ height: 28, width: '60%' }} />
          <div className="skeleton" style={{ height: 180, width: '100%' }} />
        </div>
      </div>
    );
  }

  return (
    <div style={{ maxWidth: 760, margin: '32px auto', padding: '0 16px 48px' }}>
      <div className="card" style={{ overflow: 'hidden' }}>
        <div className="card-head" style={{ background: 'var(--surface-2)' }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
            <FileSignature size={20} style={{ color: 'var(--brand)' }} />
            <div>
              <h1 style={{ margin: 0, fontSize: 18, fontWeight: 800 }}>{req.title}</h1>
              <div style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>
                {tmpl.title} · Post-Quantum ML-DSA-65 Sealed E-Signature
              </div>
            </div>
          </div>
          {req.status === 'signed' ? (
            <span className="badge badge-ok" style={{ padding: '6px 12px' }}>
              <CheckCircle2 size={14} /> Signed &amp; Sealed
            </span>
          ) : (
            <span className="badge badge-warn">Awaiting Your Signature</span>
          )}
        </div>

        <div className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 20 }}>
          <div
            style={{
              padding: 20,
              borderRadius: 'var(--radius-sm)',
              border: '1px solid var(--border)',
              background: 'var(--bg)',
              whiteSpace: 'pre-wrap',
              lineHeight: 1.65,
              fontSize: 14,
            }}
          >
            {tmpl.body_markdown}
          </div>

          {req.status === 'signed' ? (
            <div style={{ padding: 16, borderRadius: 'var(--radius-md)', background: 'var(--ok-soft)', border: '1px solid var(--ok)', color: 'var(--ok)' }}>
              <div style={{ display: 'flex', alignItems: 'center', gap: 8, fontWeight: 700, fontSize: 15 }}>
                <ShieldCheck size={18} /> Electronically Signed &amp; Filed to GoBD Vault (<span className="mono">05_Vertraege_Miete</span>)
              </div>
              <div style={{ marginTop: 8, fontSize: 13 }}>
                Signed by <strong>{req.signer_name}</strong> ({req.signer_email}) on {req.signed_at ? fmtDateTime(req.signed_at) : ''}
              </div>
              <div style={{ fontFamily: 'Georgia, serif', fontStyle: 'italic', fontSize: 24, marginTop: 10 }}>
                {req.signature_text}
              </div>
              <div className="mono" style={{ fontSize: 11, marginTop: 8, wordBreak: 'break-all' }}>
                SHA3-256: {req.audit_hash_hex}
              </div>
            </div>
          ) : (
            <form onSubmit={handleSign} style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 12 }}>
                <div>
                  <label className="field-label">Full legal name</label>
                  <input className="input" required value={signerName} onChange={(e) => setSignerName(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">Type electronic signature</label>
                  <input
                    className="input"
                    required
                    style={{ fontFamily: 'Georgia, serif', fontStyle: 'italic', fontSize: 18 }}
                    value={signature}
                    onChange={(e) => setSignature(e.target.value)}
                  />
                </div>
              </div>
              <label style={{ display: 'flex', alignItems: 'center', gap: 8, fontSize: 13 }}>
                <input type="checkbox" checked={agreed} onChange={(e) => setAgreed(e.target.checked)} required />
                I confirm that I have read the agreement and consent to sign electronically under eIDAS / German BGB.
              </label>
              <button type="submit" className="btn btn-primary btn-lg" disabled={submitting || !agreed}>
                <FileSignature size={16} /> Sign &amp; Seal Document with ML-DSA-65
              </button>
            </form>
          )}
        </div>
      </div>
    </div>
  );
}
