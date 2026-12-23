import { useEffect, useState } from 'react';
import {
  CheckCircle2,
  Copy,
  ExternalLink,
  FileDown,
  FileSignature,
  PenTool,
  Plus,
  ShieldCheck,
} from 'lucide-react';
import type { BootstrapPayload } from '../types';
import { fmtDateTime, postJson } from '../api';
import { useEscapeKey } from '../hooks/useEscapeKey';

interface Props {
  data: BootstrapPayload;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function SignView({ data, onRefresh, onNotify }: Props) {
  const isHospitality = Boolean(
    data.modules?.allowed_routes?.includes('banquet') || data.modules?.allowed_routes?.includes('pos')
  );
  const [showNew, setShowNew] = useState(false);
  const [showTemplate, setShowTemplate] = useState(false);
  useEscapeKey(showNew || showTemplate, () => { setShowNew(false); setShowTemplate(false); });
  const [templateId, setTemplateId] = useState<number>(data.sign_templates[0]?.id ?? 0);
  const [title, setTitle] = useState('');
  const [signerName, setSignerName] = useState(data.contacts[0]?.name ?? '');
  const [signerEmail, setSignerEmail] = useState(data.contacts[0]?.email_lower ?? '');
  useEffect(() => {
    if (data.sign_templates.length > 0 && !data.sign_templates.some((t) => t.id === templateId)) {
      setTemplateId(data.sign_templates[0].id);
    }
  }, [data.sign_templates, templateId]);
  const curYear = new Date().getFullYear();

  const [tTitle, setTTitle] = useState('');
  const [tCategory, setTCategory] = useState(isHospitality ? 'Bankettvertrag' : 'Vereinbarung');
  const [tBody, setTBody] = useState(
    isHospitality
      ? `## Vereinbarung\n\nZwischen ${data.company.name} und dem Kunden wird folgende Leistung vereinbart:\n\n- Veranstaltungsort & Raum\n- Stornierungsfrist: 14 Tage vor Termin\n- Zahlungsziel: 50% Anzahlung bei Buchung`
      : `## Vereinbarung\n\nZwischen ${data.company.name} und dem Unterzeichnenden wird folgende Vereinbarung getroffen:\n\n- Gegenstand & Umfang\n- Laufzeit / Termin\n- Datenschutz & Einwilligung`
  );

  const handleCreate = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      await postJson('/api/v2/sign/requests', {
        template_id: templateId,
        title: title.trim(),
        signer_name: signerName.trim(),
        signer_email: signerEmail.trim(),
      });
      setShowNew(false);
      setTitle('');
      onNotify('Live E-Sign link created — signer can sign right away');
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const handleSaveTemplate = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      await postJson('/api/v2/sign/templates', {
        title: tTitle.trim(),
        category: tCategory.trim(),
        body_markdown: tBody,
      });
      setShowTemplate(false);
      setTTitle('');
      onNotify(`Saved E-Sign template '${tTitle.trim()}'`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 18 }}>
      <div className="card card-pad">
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 10, marginBottom: 12 }}>
          <div>
            <h3 className="card-title">Digital Agreement Templates (Signature Canvas, Countersign &amp; PDF Certificate)</h3>
            <div style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>
              Signers draw or type their signature at <span className="mono">/sign/:token</span> — signed agreements auto-archive into <span className="mono">05_Vertraege_Miete</span>.
            </div>
          </div>
          <div style={{ display: 'flex', gap: 8 }}>
            <button type="button" className="btn btn-sm" onClick={() => setShowTemplate(true)}>
              <Plus size={14} /> New Template
            </button>
            <button type="button" className="btn btn-primary btn-sm" onClick={() => setShowNew(true)}>
              <Plus size={14} /> Send Contract
            </button>
          </div>
        </div>

        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(250px, 1fr))', gap: 12 }}>
          {data.sign_templates.map((t) => (
            <div
              key={t.id}
              style={{
                padding: 14,
                borderRadius: 'var(--radius-sm)',
                border: '1px solid var(--border)',
                background: 'var(--surface-2)',
                display: 'flex',
                flexDirection: 'column',
                justifyContent: 'space-between',
                gap: 10,
              }}
            >
              <div>
                <span className="badge badge-info">{t.category}</span>
                <div style={{ fontWeight: 700, fontSize: 14, marginTop: 8 }}>{t.title}</div>
              </div>
              <button type="button"
                className="btn btn-sm"
                onClick={() => {
                  setTemplateId(t.id);
                  setTitle(`${t.title} — `);
                  setShowNew(true);
                }}
              >
                <FileSignature size={13} /> Use Template
              </button>
            </div>
          ))}
        </div>
      </div>

      <div className="card">
        <div className="card-head">
          <h3 className="card-title">Signature Requests ({data.sign_requests.length})</h3>
        </div>
        <div className="table-wrap">
          <table className="data-table">
            <thead>
              <tr>
                <th>Agreement</th>
                <th>Signer</th>
                <th>Status &amp; Countersign</th>
                <th>Cryptographic Seal</th>
                <th>Actions &amp; Certificate</th>
              </tr>
            </thead>
            <tbody>
              {data.sign_requests.map((req) => {
                const link = `${window.location.origin}/sign/${req.token}`;
                return (
                  <tr key={req.id}>
                    <td style={{ fontWeight: 700 }}>{req.title}</td>
                    <td>
                      <div>{req.signer_name}</div>
                      <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>{req.signer_email}</div>
                    </td>
                    <td>
                      <div style={{ display: 'flex', flexDirection: 'column', gap: 4, alignItems: 'flex-start' }}>
                        {req.status === 'signed' ? (
                          <span className="badge badge-ok">
                            <CheckCircle2 size={11} /> Signed {req.signed_at ? fmtDateTime(req.signed_at) : ''}
                          </span>
                        ) : (
                          <span className="badge badge-warn">Awaiting Signature</span>
                        )}
                        {req.countersigner_name && (
                          <span className="badge badge-info">Countersigned: {req.countersigner_name}</span>
                        )}
                      </div>
                    </td>
                    <td>
                      {req.audit_hash_hex ? (
                        <span className="badge badge-ok mono" style={{ fontSize: 11 }}>
                          <ShieldCheck size={11} /> {req.audit_hash_hex.slice(0, 12)}… · Vault #{req.vault_doc_id}
                        </span>
                      ) : (
                        <span style={{ fontSize: 12, color: 'var(--ink-muted)' }}>Pending seal</span>
                      )}
                    </td>
                    <td style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
                      <button type="button"
                        className="btn btn-sm"
                        onClick={() => {
                          void navigator.clipboard?.writeText(link);
                          onNotify('Signing link copied to clipboard');
                        }}
                      >
                        <Copy size={12} /> Copy
                      </button>
                      <a className="btn btn-sm btn-primary" href={`/sign/${req.token}`} target="_blank" rel="noreferrer">
                        <ExternalLink size={12} /> {req.status === 'signed' ? 'View' : 'Sign Page'}
                      </a>
                      {req.status === 'signed' && !req.countersigner_name && (
                        <button type="button"
                          className="btn btn-sm btn-ok"
                          onClick={async () => {
                            try {
                              await postJson(`/api/v2/sign/requests/${req.id}/countersign`, {
                                countersigner_name: `Geschäftsführung ${data.company.name}`,
                              });
                              onNotify(`Countersigned contract #${req.id}`);
                              await onRefresh();
                            } catch (err) {
                              onNotify(String(err), true);
                            }
                          }}
                        >
                          <PenTool size={12} /> Countersign
                        </button>
                      )}
                      <a className="btn btn-sm" href={`/api/v2/sign/requests/${req.id}/certificate.pdf`} target="_blank" rel="noreferrer">
                        <FileDown size={12} /> PDF
                      </a>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      </div>

      {/* Send Contract Modal */}
      {showNew && (
        <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="Send Document for E-Signature">
          <button type="button" className="modal-scrim" aria-label="Close dialog" onClick={() => setShowNew(false)} tabIndex={-1} />
          <div className="modal-card">
            <div className="card-head">
              <h3 className="card-title">Send Document for E-Signature</h3>
              <button type="button" className="btn btn-sm" onClick={() => setShowNew(false)}>Close</button>
            </div>
            <form onSubmit={handleCreate} className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div>
                <label className="field-label">Template</label>
                <select className="select" aria-label="Agreement template" value={templateId} onChange={(e) => setTemplateId(Number(e.target.value))}>
                  {data.sign_templates.map((t) => (
                    <option key={t.id} value={t.id}>{t.title}</option>
                  ))}
                </select>
              </div>
              <div>
                <label className="field-label">Document title</label>
                <input
                  className="input"
                  required
                  aria-label="Document title"
                  placeholder={isHospitality ? 'e.g. Bankettvertrag Hochzeit Becker' : `e.g. Service Agreement ${curYear}`}
                  value={title}
                  onChange={(e) => setTitle(e.target.value)}
                />
              </div>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 12 }}>
                <div>
                  <label className="field-label">Signer name</label>
                  <input className="input" aria-label="Signer name" required value={signerName} onChange={(e) => setSignerName(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">Signer email</label>
                  <input className="input" aria-label="Signer email" type="email" required value={signerEmail} onChange={(e) => setSignerEmail(e.target.value)} />
                </div>
              </div>
              <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
                <button type="button" className="btn" onClick={() => setShowNew(false)}>Cancel</button>
                <button type="submit" className="btn btn-primary">Generate Signing Link</button>
              </div>
            </form>
          </div>
        </div>
      )}

      {/* New / Edit Template Modal */}
      {showTemplate && (
        <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="Create or Edit E-Sign Agreement Template">
          <button type="button" className="modal-scrim" aria-label="Close dialog" onClick={() => setShowTemplate(false)} tabIndex={-1} />
          <div className="modal-card" style={{ maxWidth: 620 }}>
            <div className="card-head">
              <h3 className="card-title">Create / Edit E-Sign Agreement Template</h3>
              <button type="button" className="btn btn-sm" onClick={() => setShowTemplate(false)}>Close</button>
            </div>
            <form onSubmit={handleSaveTemplate} className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div style={{ display: 'grid', gridTemplateColumns: '2fr 1fr', gap: 10 }}>
                <div>
                  <label className="field-label">Template title</label>
                  <input
                    className="input"
                    required
                    aria-label="Agreement template title"
                    placeholder={isHospitality ? 'e.g. Catering-Rahmenvertrag' : 'e.g. Standard Framework Agreement'}
                    value={tTitle}
                    onChange={(e) => setTTitle(e.target.value)}
                  />
                </div>
                <div>
                  <label htmlFor="sign-tmpl-cat" className="field-label">Category</label>
                  <input id="sign-tmpl-cat" className="input" required value={tCategory} onChange={(e) => setTCategory(e.target.value)} />
                </div>
              </div>
              <div>
                <label htmlFor="sign-tmpl-body" className="field-label">Agreement Body (Markdown / German Legal Clauses)</label>
                <textarea id="sign-tmpl-body" className="textarea" rows={8} required value={tBody} onChange={(e) => setTBody(e.target.value)} />
              </div>
              <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
                <button type="button" className="btn" onClick={() => setShowTemplate(false)}>Cancel</button>
                <button type="submit" className="btn btn-primary">Save Template</button>
              </div>
            </form>
          </div>
        </div>
      )}
    </div>
  );
}
