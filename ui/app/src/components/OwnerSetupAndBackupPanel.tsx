import { useEffect, useRef, useState } from 'react';
import { Building2, CheckCircle2, Cpu, DatabaseBackup, Download, FileSpreadsheet, ShieldCheck, SlidersHorizontal } from 'lucide-react';
import type { BootstrapPayload } from '../types';
import { downloadWithRole, handle401, humanizeEnum, postJson } from '../api';
import { SyncOfflineError, assertSyncWritable, markSyncAlive, verifyConnectionOrLock } from '../sync/syncGuard';
import { browserSupportsWebAuthn, requestPasskeyStepupToken } from '../webauthn';
import { LetterheadAndTotpCard } from './LetterheadAndTotpCard';
import { LegalProfileCard } from './LegalProfileCard';

interface Props {
  data: BootstrapPayload;
  isOwner?: boolean;
  isManager?: boolean;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

const FALLBACK_PROFILES = [
  { slug: 'minimal-books', name: 'Minimal German Books Only' },
  { slug: 'community-custom', name: 'Custom Organization Base (Books + Inbox + Projects)' },
  { slug: 'hospitality-de', name: 'Hospitality & Multi-Venue (POS + Banquet + CRM + HR)' },
  { slug: 'retail-pos', name: 'Retail & POS (POS + Inventory + Accounting)' },
  { slug: 'agency-crm', name: 'Marketing Agency & Client Operations (CRM + Pipelines + Flows)' },
  { slug: 'services-trades', name: 'Services & Trades (Projects + Quotes + Accounting)' },
  { slug: 'manufacturing-mrp', name: 'Manufacturing & Inventory (MRP + FIFO + Accounting)' },
  { slug: 'property-estate', name: 'Property & Rental Estate (Accounting + Documents + CRM)' },
];

export function OwnerSetupAndBackupPanel({ data, isOwner = true, isManager = false, onRefresh, onNotify }: Props) {
  const canEditLegalProfile = isOwner || isManager || data.session?.role === 'manager';
  const activeEntity = data.company_entities.find((c) => c.id === data.company.id);
  const profiles = (data.module_profiles && data.module_profiles.length > 0
    ? data.module_profiles.map((p) => ({ slug: p.slug, name: `${p.name} — ${p.summary}` }))
    : FALLBACK_PROFILES);
  const chartLabel = (data.company.preset || 'de_skr03').replace(/^de_/, '').replace('uni_', '').toUpperCase();
  const [companyName, setCompanyName] = useState(activeEntity?.name ?? data.company.name);
  const [legalForm, setLegalForm] = useState(activeEntity?.legal_form || data.company.legal_form || 'GmbH');
  const [vatId, setVatId] = useState(activeEntity?.vat_id || data.company.vat_id || '');
  const [city, setCity] = useState(activeEntity?.city ?? data.company.city ?? '');
  const [iban, setIban] = useState(activeEntity?.iban || data.company.iban || '');
  const [profileSlug, setProfileSlug] = useState(data.modules?.active_profile ?? '');
  const hydratedCompanyRef = useRef<number>(data.company.id);
  useEffect(() => {
    if (hydratedCompanyRef.current === data.company.id) return;
    hydratedCompanyRef.current = data.company.id;
    const ent = data.company_entities.find((c) => c.id === data.company.id);
    setCompanyName(ent?.name ?? data.company.name);
    setLegalForm(ent?.legal_form || data.company.legal_form || 'GmbH');
    setVatId(ent?.vat_id || data.company.vat_id || '');
    setCity(ent?.city ?? data.company.city ?? '');
    setIban(ent?.iban || data.company.iban || '');
    setProfileSlug(data.modules?.active_profile ?? '');
  }, [data.company.id]);
  const [aiSlug, setAiSlug] = useState(() => {
    const detected = (data.service_connectors ?? []).find(
      (s) => s.manifest.category === 'ai_cli' && s.cli_detected_on_host
    );
    return detected?.manifest.slug ?? '';
  });
  const [saving, setSaving] = useState(false);
  const [downloading, setDownloading] = useState<string | null>(null);
  const [stepupMode, setStepupMode] = useState<null | 'pq-key' | 'raw-bak'>(null);
  const [keyTotpCode, setKeyTotpCode] = useState('');
  const [verifyMsg, setVerifyMsg] = useState<string | null>(null);
  const [summary, setSummary] = useState<string | null>(null);

  const verifyBackupRoundtrip = async () => {
    setDownloading('verify-dr');
    try {
      const res = await postJson<{ ok: boolean; files_restored?: number; audit_entries_verified?: number; backup_bytes?: number }>(
        '/api/v3/backup/verify-roundtrip',
        {}
      );
      const msg = `Restore test passed: ${res.files_restored ?? 0} files decrypted & verified (${res.audit_entries_verified ?? 0} audit entries intact)`;
      setVerifyMsg(msg);
      onNotify(msg);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setDownloading(null);
    }
  };

  const downloadStepupAsset = async (mode: 'pq-key' | 'raw-bak', stepupToken: string) => {
    assertSyncWritable();
    const url = mode === 'pq-key' ? '/api/v3/backup/pq-key' : '/api/v3/backup/download?format=raw';
    const fname = mode === 'pq-key' ? 'statera-recovery-key.json' : 'statera-backup.sqlite';
    const label = mode === 'pq-key' ? 'Offline Recovery Key' : 'Raw Database Snapshot';
    let r: Response;
    try {
      r = await fetch(url, { method: 'POST', credentials: 'same-origin', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ stepup_token: stepupToken }) });
    } catch { void verifyConnectionOrLock(); throw new SyncOfflineError(); }
    if (r.status === 401) handle401();
    if (r.status >= 502) void verifyConnectionOrLock(); else if (r.status < 500) markSyncAlive();
    if (!r.ok) throw new Error((await r.text()) || `HTTP ${r.status}`);
    const blob = await r.blob();
    const objUrl = URL.createObjectURL(blob);
    const a = document.createElement('a'); a.href = objUrl; a.download = fname; document.body.appendChild(a); a.click(); a.remove(); window.setTimeout(() => URL.revokeObjectURL(objUrl), 10_000);
    setKeyTotpCode(''); setStepupMode(null); onNotify(`Downloaded ${label} (step-up verified & audited)`);
  };

  const exportStepupTotp = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!stepupMode || !keyTotpCode.trim()) return;
    const action = stepupMode === 'pq-key' ? 'export_pq_key' : 'export_raw_backup';
    setDownloading(stepupMode);
    try {
      const su = await postJson<{ ok: boolean; stepup_token?: string }>('/api/v3/auth/totp/stepup', { code: keyTotpCode.trim(), action });
      if (!su.stepup_token) throw new Error('Step-up verification failed');
      await downloadStepupAsset(stepupMode, su.stepup_token);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally { setDownloading(null); }
  };

  const exportStepupPasskey = async () => {
    if (!stepupMode) return;
    const action = stepupMode === 'pq-key' ? 'export_pq_key' : 'export_raw_backup';
    setDownloading(stepupMode);
    try {
      const tok = await requestPasskeyStepupToken({ action });
      await downloadStepupAsset(stepupMode, tok);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally { setDownloading(null); }
  };

  const runDownload = async (id: string, url: string, filename: string, label: string) => {
    setDownloading(id);
    try {
      const meta = await downloadWithRole(url, filename);
      const bits = [
        `Downloaded ${label}`,
        meta.sha3 ? `Checksum ${meta.sha3.slice(0, 12)}…` : null,
        meta.signature ? 'Signed' : null,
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
            <Building2 size={11} /> Active Entity #{data.company.id} · {chartLabel}
          </span>
        </div>
        <p style={{ margin: '0 0 14px', fontSize: 12.5, color: 'var(--ink-muted)' }}>
          Configure your real company identity, pick your industry modules, auto-detect &amp; install your German bank driver from your IBAN, and attach your own signed-in AI CLI or local Ollama in one step.
        </p>

        <form onSubmit={applyOnboarding} style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(210px, 1fr))', gap: 10 }}>
            <div>
              <label className="field-label">Company Legal Name</label>
              <input className="input" aria-label="Company Legal Name" required value={companyName} onChange={(e) => setCompanyName(e.target.value)} />
            </div>
            <div>
              <label className="field-label">Legal Form</label>
              <select className="select" aria-label="Legal Form" value={legalForm} onChange={(e) => setLegalForm(e.target.value)}>
                <option value="GmbH">GmbH</option>
                <option value="gGmbH">gGmbH</option>
                <option value="e.V.">e.V. (Eingetragener Verein)</option>
                <option value="UG (haftungsbeschränkt)">UG (haftungsbeschränkt)</option>
                <option value="GmbH & Co. KG">GmbH &amp; Co. KG</option>
                <option value="Einzelunternehmen">Einzelunternehmen</option>
                <option value="GbR">GbR</option>
                <option value="OHG">OHG</option>
                <option value="Universität / Institut">Universität / Institut</option>
                <option value="KdöR">KdöR</option>
              </select>
            </div>
            <div>
              <label className="field-label">USt-IdNr / Tax ID</label>
              <input className="input mono" aria-label="USt-IdNr / Tax ID" placeholder="DE123456789" value={vatId} onChange={(e) => setVatId(e.target.value)} />
            </div>
            <div>
              <label className="field-label">City</label>
              <input className="input" aria-label="City" placeholder="Berlin" value={city} onChange={(e) => setCity(e.target.value)} />
            </div>
          </div>

          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(250px, 1fr))', gap: 10 }}>
            <div>
              <label className="field-label">Business IBAN (Auto-Detects &amp; Installs Bank Driver)</label>
              <input
                className="input mono"
                aria-label="Business IBAN" placeholder="DE73 1005 0000 0000 0000 01 (Sparkasse / Commerzbank / any DE bank)"
                value={iban}
                onChange={(e) => setIban(e.target.value)}
              />
            </div>
            <div>
              <label className="field-label">Workspace Profile</label>
              <select className="select" aria-label="Workspace Profile" value={profileSlug} onChange={(e) => setProfileSlug(e.target.value)}>
                <option value="">Custom / Keep Current Modules</option>
                {profiles.map((p) => (
                  <option key={p.slug} value={p.slug}>{p.name}</option>
                ))}
              </select>
            </div>
            <div>
              <label className="field-label">Default BYO-AI Assistant (Optional)</label>
              <select className="select" aria-label="Default BYO-AI Assistant" value={aiSlug} onChange={(e) => setAiSlug(e.target.value)}>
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

      {isOwner && <LetterheadAndTotpCard data={data} onRefresh={onRefresh} onNotify={onNotify} />}
      {canEditLegalProfile && <LegalProfileCard data={data} onRefresh={onRefresh} onNotify={onNotify} />}

      {/* 2. 1-Click Verified GoBD Backup & Tax Audit Export Vault */}
      <div className="card card-pad">
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 8, marginBottom: 10 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <DatabaseBackup size={16} style={{ color: 'var(--brand)' }} />
            <h3 className="card-title">Encrypted Full Backup &amp; Tax Export Center</h3>
          </div>
          <span className="badge badge-ok">
            <ShieldCheck size={11} /> {data.verification?.audit_entries_verified ?? 0} Audit Entries Verified
          </span>
        </div>
        <p style={{ margin: '0 0 14px', fontSize: 12.5, color: 'var(--ink-muted)' }}>
          Zero downtime: full disaster-recovery bundles pack your database, signing keys, and archived documents into one encrypted archive while your team keeps working.
        </p>

        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(230px, 1fr))', gap: 10 }}>
          {isOwner && (
            <>
          <button
            type="button"
            className="btn btn-primary"
            disabled={downloading !== null}
            style={{ justifyContent: 'space-between', height: 'auto', padding: '12px 14px' }}
            onClick={() => void runDownload('pq-bak', '/api/v3/backup/download', 'statera-backup.enc', 'Encrypted Full Backup')}
          >
            <span style={{ textAlign: 'start' }}>
              <div style={{ fontWeight: 700, fontSize: 13 }}>Encrypted Full Backup</div>
              <div style={{ fontSize: 11, opacity: 0.85 }}>Database + keys + document archive</div>
            </span>
            <Download size={16} />
          </button>

          <button
            type="button"
            className="btn"
            disabled={downloading !== null}
            style={{ justifyContent: 'space-between', height: 'auto', padding: '12px 14px' }}
            onClick={() => setStepupMode((v) => (v === 'pq-key' ? null : 'pq-key'))}
          >
            <span style={{ textAlign: 'start' }}>
              <div style={{ fontWeight: 700, fontSize: 13 }}>Export Offline Recovery Key</div>
              <div style={{ fontSize: 11, color: 'var(--ink-muted)' }}>Requires step-up verification · store off-server</div>
            </span>
            <Download size={16} />
          </button>

          <button
            type="button"
            className="btn"
            disabled={downloading !== null}
            style={{ justifyContent: 'space-between', height: 'auto', padding: '12px 14px' }}
            onClick={() => void verifyBackupRoundtrip()}
          >
            <span style={{ textAlign: 'start' }}>
              <div style={{ fontWeight: 700, fontSize: 13 }}>Verify Backup Restore</div>
              <div style={{ fontSize: 11, color: 'var(--ink-muted)' }}>{downloading === 'verify-dr' ? 'Testing restore…' : 'Live dry-run decrypt & integrity test'}</div>
            </span>
            <ShieldCheck size={16} />
          </button>

          <button type="button" className="btn" disabled={downloading !== null} style={{ justifyContent: 'space-between', height: 'auto', padding: '12px 14px' }} onClick={() => setStepupMode((v) => (v === 'raw-bak' ? null : 'raw-bak'))}>
            <span style={{ textAlign: 'start' }}><div style={{ fontWeight: 700, fontSize: 13 }}>Raw Database Snapshot (.db)</div><div style={{ fontSize: 11, color: 'var(--ink-muted)' }}>Requires step-up verification · unencrypted copy</div></span>
            <Download size={16} />
          </button>
            </>
          )}
          {isOwner && stepupMode && (
            <form onSubmit={(e) => void exportStepupTotp(e)} style={{ gridColumn: '1 / -1', display: 'flex', flexWrap: 'wrap', gap: 8, alignItems: 'center', padding: 10, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--border)' }}>
              {browserSupportsWebAuthn() && (
                <button type="button" className="btn btn-sm btn-primary" disabled={downloading !== null} onClick={() => void exportStepupPasskey()}>
                  Verify with Passkey &amp; Download {stepupMode === 'pq-key' ? 'Recovery Key' : 'Raw Snapshot'}
                </button>
              )}
              <input className="input mono" aria-label="Authenticator 6-digit code for step-up export" placeholder="Or enter 6-digit authenticator code" value={keyTotpCode} onChange={(e) => setKeyTotpCode(e.target.value)} style={{ flex: 1, minWidth: 180 }} />
              <button type="submit" className="btn btn-sm" disabled={downloading !== null || keyTotpCode.trim().length < 6}>Verify Code &amp; Download</button>
              <button type="button" className="btn btn-sm" onClick={() => setStepupMode(null)}>Cancel</button>
            </form>
          )}

          <button
            type="button"
            className="btn"
            disabled={downloading !== null}
            style={{ justifyContent: 'space-between', height: 'auto', padding: '12px 14px' }}
            onClick={() => void runDownload('gobd', '/api/v3/export/gobd-z3.zip', 'statera-gobd-z3.zip', 'GoBD Z3 Audit Package')}
          >
            <span style={{ textAlign: 'start' }}>
              <div style={{ fontWeight: 700, fontSize: 13 }}>GoBD Z3 Audit Package</div>
              <div style={{ fontSize: 11, color: 'var(--ink-muted)' }}>index.xml + journal + Verfahrensdoku (.zip)</div>
            </span>
            <Download size={16} />
          </button>

          {Boolean(data.modules?.enabled_ids?.includes('hospitality-pos')) && (
          <button
            type="button"
            className="btn"
            disabled={downloading !== null}
            style={{ justifyContent: 'space-between', height: 'auto', padding: '12px 14px' }}
            onClick={() => void runDownload('dsfinvk', '/api/v3/pos/dsfinvk.zip', 'statera-dsfinvk.zip', 'DSFinV-K Till Export')}
          >
            <span style={{ textAlign: 'start' }}>
              <div style={{ fontWeight: 700, fontSize: 13 }}>DSFinV-K 2.4 Till Export</div>
              <div style={{ fontSize: 11, color: 'var(--ink-muted)' }}>KassenSichV TSE receipts (.zip)</div>
            </span>
            <Download size={16} />
          </button>
          )}

          <button
            type="button"
            className="btn"
            disabled={downloading !== null}
            style={{ justifyContent: 'space-between', height: 'auto', padding: '12px 14px' }}
            onClick={() => void runDownload('vd', '/api/v3/tax/verfahrensdokumentation.md', 'statera-verfahrensdokumentation.md', 'GoBD Verfahrensdokumentation')}
          >
            <span style={{ textAlign: 'start' }}>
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
            <span style={{ textAlign: 'start' }}>
              <div style={{ fontWeight: 700, fontSize: 13 }}>DATEV EXTF Buchungsstapel</div>
              <div style={{ fontSize: 11, color: 'var(--ink-muted)' }}>Direct Steuerberater import (.csv)</div>
            </span>
            <FileSpreadsheet size={16} />
          </button>
        </div>
        {verifyMsg && (
          <div className="badge badge-ok" style={{ marginTop: 10, padding: '6px 10px' }}>
            <CheckCircle2 size={12} /> {verifyMsg}
          </div>
        )}
      </div>

      {/* 3. Reversible Learned Bookkeeping Rules */}
      <div className="card card-pad">
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 8, marginBottom: 10 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <SlidersHorizontal size={16} style={{ color: 'var(--brand)' }} />
            <h3 className="card-title">Learned Bookkeeping Rules (Reversible)</h3>
          </div>
          <span className="badge badge-info">
            {(data.learned_rules ?? []).filter((r) => !r.quarantined).length} Active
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
                    {r.quarantined ? `Quarantined: ${r.quarantine_reason}` : r.niche_note || humanizeEnum(r.rule_kind)}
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
                        onNotify(`Paused rule #${r.id}`);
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
