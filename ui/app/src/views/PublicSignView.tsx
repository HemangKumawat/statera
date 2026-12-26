import { useEffect, useRef, useState } from 'react';
import { CheckCircle2, Eraser, FileDown, FileSignature, ShieldCheck } from 'lucide-react';
import { PublicLegalFooter } from '../components/PublicLegalFooter';
import type { SignRequest, SignTemplate } from '../types';
import { fmtDateTime, postPublicJson } from '../api';

interface Props {
  token: string;
}

export function PublicSignView({ token }: Props) {
  const [req, setReq] = useState<SignRequest | null>(null);
  const [tmpl, setTmpl] = useState<SignTemplate | null>(null);
  const [companyId, setCompanyId] = useState<number | null>(null);
  const [loadError, setLoadError] = useState('');
  const [submitError, setSubmitError] = useState('');
  const [reloadSeq, setReloadSeq] = useState(0);
  const [signerName, setSignerName] = useState('');
  const [signature, setSignature] = useState('');
  const [agreed, setAgreed] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [hasDrawn, setHasDrawn] = useState(false);

  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const drawingRef = useRef(false);

  useEffect(() => {
    const controller = new AbortController();
    setReq(null);
    setTmpl(null);
    setCompanyId(null);
    setLoadError('');
    setSubmitError('');
    void fetch(`/api/v2/public/sign/${encodeURIComponent(token)}`, { signal: controller.signal })
      .then((r) => r.json())
      .then((data: { ok?: boolean; error?: string; company_id?: number; signature_image_b64?: string; request?: SignRequest & { company_id?: number }; template?: SignTemplate }) => {
        if (controller.signal.aborted) return;
        if (!data.ok || !data.request || !data.template) {
          setLoadError(data.error ?? 'Signing link not found');
          return;
        }
        setReq(data.signature_image_b64 ? { ...data.request, signature_image_b64: data.signature_image_b64 } : data.request);
        setTmpl(data.template);
        setCompanyId(data.company_id ?? data.request.company_id ?? null);
        setSignerName(data.request.signer_name);
        setSignature(data.request.signature_text || data.request.signer_name);
      })
      .catch((e) => {
        if (!controller.signal.aborted) setLoadError(String(e));
      });
    return () => controller.abort();
  }, [token, reloadSeq]);

  const getPoint = (e: React.PointerEvent<HTMLCanvasElement>) => {
    const canvas = canvasRef.current;
    if (!canvas) return { x: 0, y: 0 };
    const rect = canvas.getBoundingClientRect();
    const scaleX = canvas.width / rect.width;
    const scaleY = canvas.height / rect.height;
    return {
      x: (e.clientX - rect.left) * scaleX,
      y: (e.clientY - rect.top) * scaleY,
    };
  };

  const onPointerDown = (e: React.PointerEvent<HTMLCanvasElement>) => {
    const ctx = canvasRef.current?.getContext('2d');
    if (!ctx) return;
    drawingRef.current = true;
    const { x, y } = getPoint(e);
    ctx.strokeStyle = '#111214';
    ctx.lineWidth = 2.4;
    ctx.lineCap = 'round';
    ctx.lineJoin = 'round';
    ctx.beginPath();
    ctx.moveTo(x, y);
    setHasDrawn(true);
  };

  const onPointerMove = (e: React.PointerEvent<HTMLCanvasElement>) => {
    if (!drawingRef.current) return;
    const ctx = canvasRef.current?.getContext('2d');
    if (!ctx) return;
    const { x, y } = getPoint(e);
    ctx.lineTo(x, y);
    ctx.stroke();
  };

  const onPointerUp = () => {
    drawingRef.current = false;
  };

  const clearCanvas = () => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext('2d');
    ctx?.clearRect(0, 0, canvas.width, canvas.height);
    setHasDrawn(false);
  };

  const handleSign = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!agreed || !signerName.trim() || !signature.trim()) return;
    setSubmitting(true);
    setSubmitError('');
    try {
      const imgData = hasDrawn && canvasRef.current ? canvasRef.current.toDataURL('image/png') : '';
      const res = await postPublicJson<{ request: SignRequest }>(`/api/v2/public/sign/${encodeURIComponent(token)}/complete`, {
        signer_name: signerName.trim(),
        signature_text: signature.trim(),
        signature_image_b64: imgData,
      });
      setReq({ ...res.request, signature_image_b64: imgData });
    } catch (err) {
      setSubmitError(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  };

  if (loadError) {
    return (
      <main style={{ maxWidth: 640, margin: '48px auto', padding: 20 }}>
        <div role="alert" className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          <h1 style={{ margin: 0 }}>Signing link unavailable</h1>
          <p style={{ margin: 0, color: 'var(--ink-muted)' }}>{loadError}</p>
          <div>
            <button type="button" className="btn btn-sm" onClick={() => setReloadSeq((n) => n + 1)}>Retry</button>
          </div>
        </div>
        <PublicLegalFooter companyId={companyId} />
      </main>
    );
  }

  if (!req || !tmpl) {
    return (
      <main style={{ maxWidth: 720, margin: '48px auto', padding: 20 }}>
        <div className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          <div className="skeleton" style={{ height: 28, width: '60%' }} />
          <div className="skeleton" style={{ height: 180, width: '100%' }} />
        </div>
        <PublicLegalFooter companyId={companyId} />
      </main>
    );
  }

  return (
    <main style={{ maxWidth: 760, margin: '32px auto', padding: '0 16px 48px' }}>
      <div className="card" style={{ overflow: 'hidden' }}>
        <div className="card-head" style={{ background: 'var(--surface-2)' }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
            <FileSignature size={20} style={{ color: 'var(--brand)' }} />
            <div>
              <h1 style={{ margin: 0, fontSize: 18, fontWeight: 800 }}>{req.title}</h1>
              <div style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>
                {tmpl.title} · Tamper-Evident Digital Signature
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
              lineHeight: 1.65,
              fontSize: 14,
              display: 'flex',
              flexDirection: 'column',
              gap: 8,
            }}
          >
            {tmpl.body_markdown.split('\n').map((line, i) => {
              const trimmed = line.trim();
              if (!trimmed) return <div key={i} style={{ height: 4 }} />;
              if (trimmed.startsWith('### ')) return <h3 key={i} style={{ margin: '6px 0 2px', fontSize: 15, fontWeight: 700 }}>{trimmed.slice(4)}</h3>;
              if (trimmed.startsWith('## ')) return <h2 key={i} style={{ margin: '8px 0 2px', fontSize: 16.5, fontWeight: 700 }}>{trimmed.slice(3)}</h2>;
              if (trimmed.startsWith('# ')) return <h2 key={i} style={{ margin: '4px 0 4px', fontSize: 18, fontWeight: 800 }}>{trimmed.slice(2)}</h2>;
              if (trimmed.startsWith('- ') || trimmed.startsWith('* ')) {
                return <div key={i} style={{ paddingInlineStart: 14 }}>• {trimmed.slice(2)}</div>;
              }
              return <p key={i} style={{ margin: 0 }}>{trimmed}</p>;
            })}
          </div>

          {req.status === 'signed' ? (
            <div style={{ padding: 16, borderRadius: 'var(--radius-md)', background: 'var(--ok-soft)', border: '1px solid var(--ok)', color: 'var(--ok)' }}>
              <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 8 }}>
                <div style={{ display: 'flex', alignItems: 'center', gap: 8, fontWeight: 700, fontSize: 15 }}>
                  <ShieldCheck size={18} /> Signed &amp; Archived in Tamper-Evident Vault
                </div>
                <a className="btn btn-sm btn-primary" href={`/api/v2/public/sign/${encodeURIComponent(token)}/certificate.pdf`} target="_blank" rel="noreferrer">
                  <FileDown size={13} /> Download Sealed Certificate PDF
                </a>
              </div>
              <div style={{ marginTop: 8, fontSize: 13 }}>
                Signed by <strong>{req.signer_name}</strong> ({req.signer_email}) on {req.signed_at ? fmtDateTime(req.signed_at) : ''}
              </div>
              {req.signature_image_b64?.startsWith('data:image/png;base64,') ? (
                <div style={{ marginTop: 10, padding: 8, background: '#fff', borderRadius: 6, width: 'fit-content' }}>
                  <img src={req.signature_image_b64} alt="Handwritten signature" style={{ height: 70, display: 'block' }} />
                </div>
              ) : (
                <div style={{ fontFamily: 'Georgia, serif', fontStyle: 'italic', fontSize: 24, marginTop: 10 }}>
                  {req.signature_text}
                </div>
              )}
              <div className="mono" style={{ fontSize: 11, marginTop: 8, wordBreak: 'break-all' }}>
                Document Fingerprint: {req.audit_hash_hex}
              </div>
            </div>
          ) : (
            <form onSubmit={handleSign} style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
              <div className="form-grid-2">
                <div>
                  <label htmlFor="sign-full-name" className="field-label">Full legal name</label>
                  <input id="sign-full-name" className="input" required value={signerName} onChange={(e) => setSignerName(e.target.value)} />
                </div>
                <div>
                  <label htmlFor="sign-typed-confirm" className="field-label">Typed signature confirmation</label>
                  <input
                    id="sign-typed-confirm"
                    className="input"
                    required
                    style={{ fontFamily: 'Georgia, serif', fontStyle: 'italic', fontSize: 18 }}
                    value={signature}
                    onChange={(e) => setSignature(e.target.value)}
                  />
                </div>
              </div>

              <div>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 6 }}>
                  <label className="field-label" style={{ margin: 0 }}>Draw handwritten signature (Mouse or Touch)</label>
                  <button type="button" className="btn btn-sm" onClick={clearCanvas}>
                    <Eraser size={12} /> Clear Pad
                  </button>
                </div>
                <canvas
                  ref={canvasRef}
                  width={680}
                  height={140}
                  onPointerDown={onPointerDown}
                  onPointerMove={onPointerMove}
                  onPointerUp={onPointerUp}
                  onPointerCancel={onPointerUp}
                  onPointerLeave={onPointerUp}
                  style={{
                    width: '100%',
                    height: 140,
                    background: '#ffffff',
                    border: '1.5px dashed var(--border-strong)',
                    borderRadius: 'var(--radius-sm)',
                    cursor: 'crosshair',
                    touchAction: 'none',
                  }}
                />
              </div>

              <label style={{ display: 'flex', alignItems: 'center', gap: 8, fontSize: 13 }}>
                <input type="checkbox" checked={agreed} onChange={(e) => setAgreed(e.target.checked)} required />
                I confirm that I have read the agreement and consent to sign electronically under eIDAS / German BGB.
              </label>
              {submitError && (
                <div role="alert" style={{ padding: '8px 12px', borderRadius: 'var(--radius-sm)', background: 'var(--danger-soft)', border: '1px solid var(--danger)', color: 'var(--danger)', fontSize: 13 }}>
                  Could not submit signature: {submitError}
                </div>
              )}
              <button type="submit" className="btn btn-primary btn-lg" disabled={submitting || !agreed}>
                <FileSignature size={16} /> Sign &amp; Seal Document
              </button>
            </form>
          )}
        </div>
        <PublicLegalFooter companyId={companyId} />
      </div>
    </main>
  );
}
