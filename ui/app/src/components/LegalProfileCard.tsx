import { useEffect, useRef, useState } from 'react';
import { CheckCircle2, Scale } from 'lucide-react';
import type { BootstrapPayload } from '../types';
import { getJson, postJson } from '../api';

interface Props {
  data: BootstrapPayload;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

interface LegalProfileDto {
  impressum_url: string;
  datenschutz_url: string;
  bfsg_statement_url: string;
  legal_entity_line: string;
  prior_year_turnover_minor: number;
  kleinunternehmer_active: boolean;
}

function isValidLegalUrl(raw: string): boolean {
  const t = raw.trim();
  if (!t) return true;
  if (/[\x00-\x1f\x7f\s"'<>\\]/.test(t) || t.startsWith('//')) return false;
  if (t.startsWith('/')) return true;
  try {
    const u = new URL(t);
    return (u.protocol === 'https:' || u.protocol === 'http:') && u.hostname.length > 0 && !u.username && !u.password;
  } catch {
    return false;
  }
}

export function LegalProfileCard({ data, onRefresh, onNotify }: Props) {
  const [entityLine, setEntityLine] = useState('');
  const [impressumUrl, setImpressumUrl] = useState('');
  const [datenschutzUrl, setDatenschutzUrl] = useState('');
  const [bfsgUrl, setBfsgUrl] = useState('');
  const [priorTurnoverEur, setPriorTurnoverEur] = useState('0');
  const [kuActive, setKuActive] = useState(false);
  const [saving, setSaving] = useState(false);
  const [loadError, setLoadError] = useState('');
  const [loaded, setLoaded] = useState(false);
  const [reloadKey, setReloadKey] = useState(0);
  const hydratedIdRef = useRef<number | null>(null);

  useEffect(() => {
    const cid = data.company.id;
    if (hydratedIdRef.current === cid && reloadKey === 0) return;
    setEntityLine('');
    setImpressumUrl('');
    setDatenschutzUrl('');
    setBfsgUrl('');
    setPriorTurnoverEur('0.00');
    setKuActive(false);
    setLoadError('');
    setLoaded(false);
    const ac = new AbortController();
    void getJson<{ ok?: boolean; overview?: { legal_profile?: LegalProfileDto } }>('/api/v3/compliance/2027', { signal: ac.signal })
      .then((res) => {
        if (ac.signal.aborted) return;
        const lp = res.overview?.legal_profile;
        if (lp) {
          setEntityLine(lp.legal_entity_line ?? '');
          setImpressumUrl(lp.impressum_url ?? '');
          setDatenschutzUrl(lp.datenschutz_url ?? '');
          setBfsgUrl(lp.bfsg_statement_url ?? '');
          setPriorTurnoverEur(((lp.prior_year_turnover_minor ?? 0) / 100).toFixed(2));
          setKuActive(Boolean(lp.kleinunternehmer_active));
        }
        hydratedIdRef.current = cid;
        setLoaded(true);
      })
      .catch((err) => {
        if (!ac.signal.aborted) {
          hydratedIdRef.current = null;
          setLoaded(false);
          setLoadError(err instanceof Error ? err.message : 'Failed to load legal profile');
        }
      });
    return () => {
      ac.abort();
    };
  }, [data.company.id, reloadKey]);

  const handleSave = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!loaded) {
      onNotify('Wait for the existing legal profile to load before saving', true);
      return;
    }
    for (const [label, val] of [
      ['Impressum URL', impressumUrl],
      ['Privacy Policy URL', datenschutzUrl],
      ['Accessibility Statement URL', bfsgUrl],
    ] as const) {
      if (!isValidLegalUrl(val)) {
        onNotify(`${label} must start with https://, http://, or a relative /path (not //)`, true);
        return;
      }
    }
    setSaving(true);
    try {
      const priorMinor = Math.max(0, Math.round((Number(priorTurnoverEur.replace(',', '.')) || 0) * 100));
      await postJson('/api/v3/compliance/legal-profile', {
        legal_entity_line: entityLine.trim(),
        impressum_url: impressumUrl.trim(),
        datenschutz_url: datenschutzUrl.trim(),
        bfsg_statement_url: bfsgUrl.trim(),
        prior_year_turnover_minor: priorMinor,
        kleinunternehmer_active: kuActive,
      });
      onNotify('Saved public legal footer & statutory compliance profile');
      await onRefresh();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="card card-pad">
      <div style={{ display: 'flex', alignItems: 'center', gap: 8, marginBottom: 8 }}>
        <Scale size={16} style={{ color: 'var(--brand)' }} />
        <h3 className="card-title">Public Portal Legal Footer (§ 5 DDG · DSGVO · BFSG)</h3>
      </div>
      <p style={{ margin: '0 0 12px', fontSize: 12.5, color: 'var(--ink-muted)' }}>
        Published automatically on all customer-facing portals (forms, booking, ordering, vouchers, e-sign, and withdrawal).
      </p>
      {loadError && (
        <div role="alert" style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 10, padding: '8px 10px', marginBottom: 10, borderRadius: 'var(--radius-sm)', background: 'var(--danger-soft)', color: 'var(--danger)', fontSize: 12.5 }}>
          <span>Could not load saved legal profile: {loadError}</span>
          <button type="button" className="btn btn-sm" onClick={() => setReloadKey((k) => k + 1)}>
            Retry
          </button>
        </div>
      )}
      <form onSubmit={(e) => void handleSave(e)} style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
        <label style={{ display: 'block' }}>
          <span className="field-label">Public Legal Entity Line</span>
          <input
            className="input"
            placeholder="Example GmbH · Musterstraße 12, 10115 Berlin · Amtsgericht Charlottenburg HRB 12345 B"
            value={entityLine}
            onChange={(e) => setEntityLine(e.target.value)}
          />
        </label>
        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(220px, 1fr))', gap: 8 }}>
          <label style={{ display: 'block' }}>
            <span className="field-label">Impressum URL (§ 5 DDG)</span>
            <input className="input" type="text" placeholder="https://example.de/impressum or /impressum" value={impressumUrl} onChange={(e) => setImpressumUrl(e.target.value)} />
          </label>
          <label style={{ display: 'block' }}>
            <span className="field-label">Privacy Policy URL (DSGVO)</span>
            <input className="input" type="text" placeholder="https://example.de/datenschutz or /datenschutz" value={datenschutzUrl} onChange={(e) => setDatenschutzUrl(e.target.value)} />
          </label>
          <label style={{ display: 'block' }}>
            <span className="field-label">Accessibility Statement URL (BFSG)</span>
            <input className="input" type="text" placeholder="https://example.de/barrierefreiheit or /barrierefreiheit" value={bfsgUrl} onChange={(e) => setBfsgUrl(e.target.value)} />
          </label>
        </div>
        <div style={{ display: 'flex', flexWrap: 'wrap', gap: 14, alignItems: 'center' }}>
          <label style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 12.5 }}>
            <input type="checkbox" checked={kuActive} onChange={(e) => setKuActive(e.target.checked)} />
            <span>§ 19 UStG Kleinunternehmerregelung active</span>
          </label>
          <label style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 12.5 }}>
            <span className="field-label" style={{ margin: 0 }}>Prior-Year Turnover (€)</span>
            <input className="input num" style={{ width: 120 }} value={priorTurnoverEur} onChange={(e) => setPriorTurnoverEur(e.target.value)} />
          </label>
          <button type="submit" className="btn btn-primary btn-sm" disabled={saving || !loaded}>
            <CheckCircle2 size={13} /> {saving ? 'Saving…' : !loaded ? 'Loading…' : 'Save Legal Profile'}
          </button>
        </div>
      </form>
    </div>
  );
}
