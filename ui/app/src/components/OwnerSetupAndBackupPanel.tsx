import { useState } from 'react';
import {
  Building2,
  CheckCircle2,
  DatabaseBackup,
  Download,
  FileSpreadsheet,
  ShieldCheck,
  SlidersHorizontal,
  Cpu,
} from 'lucide-react';
import type { BootstrapPayload } from '../types';
import { downloadWithRole, postJson } from '../api';

interface Props {
  data: BootstrapPayload;
  isOwner?: boolean;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

const FALLBACK_PROFILES = [
  { slug: 'hospitality-de', name: 'Hospitality & Multi-Venue (POS + Banquet + CRM + HR)' },
  { slug: 'retail-pos', name: 'Retail & POS (POS + Inventory + Accounting)' },
  { slug: 'agency-crm', name: 'Marketing Agency / GoHighLevel Suite (CRM + Pipelines + Flows)' },
  { slug: 'services-trades', name: 'Services & Trades (Projects + Quotes + Accounting)' },
  { slug: 'manufacturing-mrp', name: 'Manufacturing & Inventory (MRP + FIFO + Accounting)' },
  { slug: 'property-estate', name: 'Property & Rental Estate (Accounting + Documents + CRM)' },
  { slug: 'minimal-books', name: 'Minimal GoBD Core Ledger Only (Ring-0)' },
];

export function OwnerSetupAndBackupPanel({ data, isOwner = true, onRefresh, onNotify }: Props) {
  const activeEntity = data.company_entities.find((c) => c.id === data.company.id);
  const profiles = (data.module_profiles && data.module_profiles.length > 0
    ? data.module_profiles.map((p) => ({ slug: p.slug, name: `${p.name} — ${p.summary}` }))
    : FALLBACK_PROFILES);
  const [companyName, setCompanyName] = useState(activeEntity?.name ?? data.company.name);
  const [legalForm, setLegalForm] = useState(activeEntity?.legal_form || 'GmbH');
  const [vatId, setVatId] = useState(activeEntity?.vat_id || '');
  const [city, setCity] = useState(activeEntity?.city || 'Berlin');
  const [iban, setIban] = useState(activeEntity?.iban || data.company.iban || '');
  const [profileSlug, setProfileSlug] = useState(profiles[0]?.slug ?? 'hospitality-de');
  const [aiSlug, setAiSlug] = useState(() => {
    const detected = (data.service_connectors ?? []).find(
      (s) => s.manifest.category === 'ai_cli' && s.cli_detected_on_host
    );
    return detected?.manifest.slug ?? '';
  });
  const [saving, setSaving] = useState(false);
  const [downloading, setDownloading] = useState<string | null>(null);
  const [summary, setSummary] = useState<string | null>(null);

  const runDownload = async (id: string, url: string, filename: string, label: string) => {
    setDownloading(id);
    try {
      const meta = await downloadWithRole(url, filename);
      const bits = [
        `Downloaded ${label}`,
        meta.backupCipher ? `[${meta.backupCipher}]` : null,
        meta.sha3 ? `SHA3 ${meta.sha3.slice(0, 12)}…` : null,
        meta.mlDsaSig ? 'ML-DSA-65 signed' : null,
      ].filter(Boolean);
      onNotify(bits.join(' · '));
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setDownloading(null);
    }
  };

  const aiOptions = (data.service_connectors ?? []).filter((s) =>
    s.manifest.category.startsWith('ai_')
  );

  const applyOnboarding = async (e: React.FormEvent) => {
    e.preventDefault();
    setSaving(true);
    try {
      const res = await postJson<{
        ok: boolean;
        company: { name: string };
        applied_profile?: string;
        auto_installed_bank?: string;
        activated_ai?: string;
      }>('/api/v3/onboarding/apply', {
        company_name: companyName.trim(),
        legal_form: legalForm.trim(),
        vat_id: vatId.trim(),
        city: city.trim(),
        iban: iban.trim(),
        profile_slug: profileSlug,
        ai_provider_slug: aiSlug,
      });
      const bits = [
        `Saved ${res.company.name}`,
        res.applied_profile ? `Profile: ${res.applied_profile}` : null,
        res.auto_installed_bank ? `Auto-installed bank: ${res.auto_installed_bank}` : null,
        res.activated_ai ? `AI: ${res.activated_ai}` : null,
      ].filter(Boolean);
      const msg = bits.join(' · ');
      setSummary(msg);
      onNotify(msg);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setSaving(false);
    }
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 18 }}>
      {/* 1. 60-Second Guided Owner Setup Wizard */}
      {isOwner && (
      <div className="card card-pad">
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 8, marginBottom: 10 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <Cpu size={16} style={{ color: 'var(--brand)' }} />
            <h3 className="card-title">Guided Owner Setup Wizard (Zero CLI Required)</h3>
          </div>
          <span className="badge badge-ok">
            <Building2 size={11} /> Active Entity #{data.company.id} · SKR03
          </span>
        </div>
        <p style={{ margin: '0 0 14px', fontSize: 12.5, color: 'var(--ink-muted)' }}>
          Configure your real company identity, pick your industry modules, auto-detect &amp; install your German bank driver from your IBAN, and attach your own signed-in AI CLI or local Ollama in one step.
        </p>

        <form onSubmit={applyOnboarding} style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(210px, 1fr))', gap: 10 }}>
            <div>
              <label className="field-label">Company Legal Name</label>
              <input className="input" required value={companyName} onChange={(e) => setCompanyName(e.target.value)} />
            </div>
            <div>
              <label className="field-label">Legal Form</label>
              <select className="select" value={legalForm} onChange={(e) => setLegalForm(e.target.value)}>
                <option value="GmbH">GmbH</option>
                <option value="UG (haftungsbeschränkt)">UG (haftungsbeschränkt)</option>
                <option value="GmbH & Co. KG">GmbH &amp; Co. KG</option>
                <option value="Einzelunternehmen">Einzelunternehmen</option>
                <option value="GbR">GbR</option>
                <option value="OHG">OHG</option>
              </select>
            </div>
            <div>
              <label className="field-label">USt-IdNr / Tax ID</label>
              <input className="input mono" aria-label="DE123456789" placeholder="DE123456789" value={vatId} onChange={(e) => setVatId(e.target.value)} />
            </div>
            <div>
              <label className="field-label">City</label>
              <input className="input" aria-label="Berlin" placeholder="Berlin" value={city} onChange={(e) => setCity(e.target.value)} />
            </div>
          </div>

          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(250px, 1fr))', gap: 10 }}>
            <div>
              <label className="field-label">Business IBAN (Auto-Detects &amp; Installs Bank Driver)</label>
              <input
                className="input mono"
                aria-label="DE02 1005 0000 0000 0000 01 (Sparkasse / Commerzbank / any DE bank)" placeholder="DE02 1005 0000 0000 0000 01 (Sparkasse / Commerzbank / any DE bank)"
                value={iban}
                onChange={(e) => setIban(e.target.value)}
              />
            </div>
            <div>
              <label className="field-label">Modular Industry Profile (Ring-1)</label>
              <select className="select" value={profileSlug} onChange={(e) => setProfileSlug(e.target.value)}>
                {profiles.map((p) => (
                  <option key={p.slug} value={p.slug}>{p.name}</option>
                ))}
              </select>
            </div>
            <div>
              <label className="field-label">Default BYO-AI Assistant (Optional)</label>
              <select className="select" value={aiSlug} onChange={(e) => setAiSlug(e.target.value)}>
                <option value="">Local Deterministic KB &amp; Ops Engine (Zero External AI)</option>
                {aiOptions.map((s) => (
                  <option key={s.manifest.slug} value={s.manifest.slug}>
                    {s.manifest.name}{s.cli_detected_on_host ? ' ✓ Detected on host' : ''}
                  </option>
                ))}
              </select>
            </div>
          </div>

          <div style={{ display: 'flex', alignItems: 'center', gap: 10, flexWrap: 'wrap' }}>
            <button type="submit" className="btn btn-primary" disabled={saving}>
              <SlidersHorizontal size={14} /> {saving ? 'Applying Setup…' : 'Apply Company Setup & Modules'}
            </button>
            {summary && (
              <span className="badge badge-ok" style={{ padding: '6px 10px' }}>
                <CheckCircle2 size={12} /> {summary}
              </span>
            )}
          </div>
        </form>
      </div>
      )}

      {/* 2. 1-Click Verified GoBD Backup & Tax Audit Export Vault */}
      <div className="card card-pad">
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 8, marginBottom: 10 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <DatabaseBackup size={16} style={{ color: 'var(--brand)' }} />
            <h3 className="card-title">1-Click Hot GoBD Backup &amp; German Fiscal Export Center</h3>
          </div>
          <span className="badge badge-ok">
            <ShieldCheck size={11} /> {data.verification?.audit_entries_verified ?? 0} ML-DSA-65 Audit Links Verified
          </span>
        </div>
        <p style={{ margin: '0 0 14px', fontSize: 12.5, color: 'var(--ink-muted)' }}>
          Zero lock-in, zero downtime: hot backups use SQLite <code>VACUUM INTO</code> sealed natively with <code>ML-KEM-1024 + X25519 + AES-256-GCM</code> and detached-signed with <code>FIPS 204 ML-DSA-65</code> while POS keeps ringing.
        </p>

        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(230px, 1fr))', gap: 10 }}>
          {isOwner && (
            <>
          <button
            type="button"
            className="btn btn-primary"
            disabled={downloading !== null}
            style={{ justifyContent: 'space-between', height: 'auto', padding: '12px 14px' }}
            onClick={() => void runDownload('pq-bak', '/api/v3/backup/download', 'statera-backup.statera.pqenc', 'PQ-Sealed Hot Backup')}
          >
            <span style={{ textAlign: 'left' }}>
              <div style={{ fontWeight: 700, fontSize: 13 }}>PQ-Sealed Hot Backup (.pqenc)</div>
              <div style={{ fontSize: 11, opacity: 0.85 }}>ML-KEM-1024 + X25519 + ML-DSA-65</div>
            </span>
            <Download size={16} />
          </button>

          <button
            type="button"
            className="btn"
            disabled={downloading !== null}
            style={{ justifyContent: 'space-between', height: 'auto', padding: '12px 14px' }}
            onClick={() => void runDownload('pq-key', '/api/v3/backup/pq-key', 'statera-vault-unseal.pqkey', 'PQ Offline Recovery Key')}
          >
            <span style={{ textAlign: 'left' }}>
              <div style={{ fontWeight: 700, fontSize: 13 }}>Export PQ Recovery Key (.pqkey)</div>
              <div style={{ fontSize: 11, color: 'var(--ink-muted)' }}>Store off-host to unseal .pqenc backups</div>
            </span>
            <Download size={16} />
          </button>

          <button
            type="button"
            className="btn"
            disabled={downloading !== null}
            style={{ justifyContent: 'space-between', height: 'auto', padding: '12px 14px' }}
            onClick={() => void runDownload('raw-bak', '/api/v3/backup/download?format=raw', 'statera-backup.sqlite', 'Raw SQLite Backup')}
          >
            <span style={{ textAlign: 'left' }}>
              <div style={{ fontWeight: 700, fontSize: 13 }}>Raw SQLite Snapshot (.sqlite)</div>
              <div style={{ fontSize: 11, color: 'var(--ink-muted)' }}>Owner-explicit unencrypted + ML-DSA-65</div>
            </span>
            <Download size={16} />
          </button>
            </>
          )}

          <button
            type="button"
            className="btn"
            disabled={downloading !== null}
            style={{ justifyContent: 'space-between', height: 'auto', padding: '12px 14px' }}
            onClick={() => void runDownload('gobd', '/api/v3/export/gobd-z3.zip', 'statera-gobd-z3.zip', 'GoBD Z3 Audit Package')}
          >
            <span style={{ textAlign: 'left' }}>
              <div style={{ fontWeight: 700, fontSize: 13 }}>GoBD Z3 Audit Package</div>
              <div style={{ fontSize: 11, color: 'var(--ink-muted)' }}>index.xml + journal + Verfahrensdoku (.zip)</div>
            </span>
            <Download size={16} />
          </button>

          <button
            type="button"
            className="btn"
            disabled={downloading !== null}
            style={{ justifyContent: 'space-between', height: 'auto', padding: '12px 14px' }}
            onClick={() => void runDownload('dsfinvk', '/api/v3/pos/dsfinvk.zip', 'statera-dsfinvk.zip', 'DSFinV-K Till Export')}
          >
            <span style={{ textAlign: 'left' }}>
              <div style={{ fontWeight: 700, fontSize: 13 }}>DSFinV-K 2.4 Till Export</div>
              <div style={{ fontSize: 11, color: 'var(--ink-muted)' }}>KassenSichV TSE receipts (.zip)</div>
            </span>
            <Download size={16} />
          </button>

          <button
            type="button"
            className="btn"
            disabled={downloading !== null}
            style={{ justifyContent: 'space-between', height: 'auto', padding: '12px 14px' }}
            onClick={() => void runDownload('vd', '/api/v3/tax/verfahrensdokumentation.md', 'statera-verfahrensdokumentation.md', 'GoBD Verfahrensdokumentation')}
          >
            <span style={{ textAlign: 'left' }}>
              <div style={{ fontWeight: 700, fontSize: 13 }}>GoBD Verfahrensdokumentation</div>
              <div style={{ fontSize: 11, color: 'var(--ink-muted)' }}>Auto-generated 4-section BMF doc (.md)</div>
            </span>
            <FileSpreadsheet size={16} />
          </button>

          <button
            type="button"
            className="btn"
            disabled={downloading !== null}
            style={{ justifyContent: 'space-between', height: 'auto', padding: '12px 14px' }}
            onClick={() => void runDownload('datev', '/api/v1/export/datev.csv', 'statera-datev-extf.csv', 'DATEV EXTF Buchungsstapel')}
          >
            <span style={{ textAlign: 'left' }}>
              <div style={{ fontWeight: 700, fontSize: 13 }}>DATEV EXTF Buchungsstapel</div>
              <div style={{ fontSize: 11, color: 'var(--ink-muted)' }}>Direct Steuerberater import (.csv)</div>
            </span>
            <FileSpreadsheet size={16} />
          </button>
        </div>
      </div>

      {/* 3. Mini-Note 06: Reversible Tenant-Scoped Learned Rules (ML-DSA-65 Sealed) */}
      <div className="card card-pad">
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 8, marginBottom: 10 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <SlidersHorizontal size={16} style={{ color: 'var(--brand)' }} />
            <h3 className="card-title">Learned Business Ontology Rules (Mini-Note 06 · Reversible)</h3>
          </div>
          <span className="badge badge-info">
            {(data.learned_rules ?? []).filter((r) => !r.quarantined).length} Active · ML-DSA-65 Audited
          </span>
        </div>
        {(data.learned_rules ?? []).length === 0 ? (
          <div style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>
            No tenant rules promoted yet. Click <strong>Approve &amp; Learn Rule</strong> on any Reactive Assurance card on Overview to teach Statera your recurring vendors &amp; niches automatically.
          </div>
        ) : (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
            {(data.learned_rules ?? []).map((r) => (
              <div
                key={r.id}
                style={{
                  padding: '8px 12px',
                  borderRadius: 'var(--radius-sm)',
                  border: '1px solid var(--border)',
                  background: 'var(--surface-2)',
                  opacity: r.quarantined ? 0.6 : 1,
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  gap: 10,
                  flexWrap: 'wrap',
                }}
              >
                <div>
                  <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap' }}>
                    <span className={`badge ${r.quarantined ? 'badge-neutral' : 'badge-ok'}`} style={{ fontSize: 10.5 }}>
                      {r.quarantined ? 'QUARANTINED' : r.assurance_band.toUpperCase()}
                    </span>
                    <strong style={{ fontSize: 12.5 }}>&ldquo;{r.match_pattern}&rdquo;</strong>
                    <span style={{ fontSize: 12, color: 'var(--ink-muted)' }}>→ {r.target_value}</span>
                  </div>
                  <div style={{ fontSize: 11.5, color: 'var(--ink-muted)', marginTop: 2 }}>
                    {r.quarantined ? `Quarantined: ${r.quarantine_reason}` : r.niche_note || r.rule_kind}
                  </div>
                </div>
                {!r.quarantined && (
                  <button
                    type="button"
                    className="btn btn-sm"
                    onClick={async () => {
                      try {
                        await postJson(`/api/v3/ontology/rules/${r.id}/quarantine`, {
                          reason: 'Quarantined via Setup & Backups UI',
                        });
                        onNotify(`Quarantined rule #${r.id} (ML-DSA-65 audited)`);
                        await onRefresh();
                      } catch (err) {
                        onNotify(err instanceof Error ? err.message : String(err), true);
                      }
                    }}
                  >
                    Quarantine
                  </button>
                )}
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
