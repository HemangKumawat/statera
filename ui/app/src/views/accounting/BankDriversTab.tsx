import { useEffect, useState } from 'react';
import { Building2, CheckCircle2, CloudDownload, Landmark, Plug, ShieldCheck, Trash2 } from 'lucide-react';
import type { BankDriverStatusRow, BootstrapPayload } from '../../types';
import { postJson } from '../../api';

interface Props {
  data: BootstrapPayload;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

interface IbanDetectResult {
  iban_normalized: string;
  iban_valid_checksum: boolean;
  country: string;
  blz: string;
  matched_slug: string;
  bank_name: string;
  bic_hint: string;
  recommended_rail: string;
}

export function BankDriversTab({ data, onRefresh, onNotify }: Props) {
  const drivers = data.bank_drivers ?? [];
  const connected = data.bank_rails ?? [];

  const [iban, setIban] = useState('DE02 1005 0000 0000 0000 01');
  const [label, setLabel] = useState('Berliner Sparkasse Tageskasse');
  const [driverSlug, setDriverSlug] = useState('');
  const [railKind, setRailKind] = useState('fints_3_hbci');
  const [endpointOverride, setEndpointOverride] = useState('');
  const [userId, setUserId] = useState('');
  const [customerId, setCustomerId] = useState('');
  const [preferGithub, setPreferGithub] = useState(false);
  const [githubRepo, setGithubRepo] = useState('HemangKumawat/statera');
  const [customSlug, setCustomSlug] = useState('');
  const [mt940Text, setMt940Text] = useState('');
  const [showMt940, setShowMt940] = useState(false);
  const [detected, setDetected] = useState<IbanDetectResult | null>(null);
  const [busy, setBusy] = useState<string | null>(null);

  useEffect(() => {
    const clean = iban.replace(/\s+/g, '');
    if (clean.length < 8) {
      setDetected(null);
      return;
    }
    let active = true;
    const timer = setTimeout(() => {
      fetch(`/api/v3/banks/detect-iban?iban=${encodeURIComponent(iban)}`, { credentials: 'same-origin' })
        .then((r) => (r.ok ? r.json() : null))
        .then((d: { match?: IbanDetectResult } | null) => {
          if (active && d?.match) {
            setDetected(d.match);
            if (!driverSlug) setRailKind(d.match.recommended_rail);
          }
        })
        .catch(() => {});
    }, 220);
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [iban, driverSlug]);

  const handleConnect = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy('connect');
    try {
      const res = await postJson<{
        driver?: BankDriverStatusRow;
        account?: { account_label: string; bank_code: string; rail_kind: string };
        github_note?: string | null;
      }>('/api/v3/banks/connect', {
        iban: iban.trim(),
        account_label: label.trim(),
        driver_slug: driverSlug || undefined,
        rail_kind: railKind,
        endpoint: endpointOverride.trim() || undefined,
        user_id: userId.trim(),
        customer_id: customerId.trim(),
        prefer_github: preferGithub,
        github_repo: githubRepo.trim() || undefined,
      });
      const src = res.driver?.source_kind ?? 'bundled';
      onNotify(
        `Connected ${res.account?.account_label ?? 'bank'} (BLZ ${res.account?.bank_code ?? ''}) via ${res.driver?.manifest.slug ?? ''} [${src}]`
      );
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setBusy(null);
    }
  };

  const installDriver = async (slug: string, fromGithub: boolean) => {
    setBusy(`inst:${slug}`);
    try {
      const res = await postJson<{ driver?: BankDriverStatusRow }>('/api/v3/banks/drivers/install', {
        slug,
        prefer_github: fromGithub,
        github_repo: githubRepo.trim() || undefined,
      });
      onNotify(`Installed bank mini-module "${slug}" (${res.driver?.source_kind ?? 'bundled'})`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setBusy(null);
    }
  };

  const removeDriver = async (slug: string) => {
    setBusy(`rm:${slug}`);
    try {
      await postJson(`/api/v3/banks/drivers/${slug}/remove`);
      onNotify(`Removed bank mini-module "${slug}" (statements & GL preserved)`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setBusy(null);
    }
  };

  const syncRailNow = async (railId: number, labelStr: string) => {
    setBusy(`sync:${railId}`);
    try {
      const res = await postJson<{ report?: { imported?: number; duplicates?: number } }>(
        `/api/v3/banking/rails/${railId}/sync`,
        {}
      );
      onNotify(`Synced ${labelStr}: ${res.report?.imported ?? 0} imported, ${res.report?.duplicates ?? 0} duplicates`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setBusy(null);
    }
  };

  const importMt940 = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!mt940Text.trim()) return;
    setBusy('mt940');
    try {
      const res = await postJson<{ report?: { imported?: number; duplicates?: number } }>(
        '/api/v3/banking/import-mt940',
        { bank_account: connected[0]?.iban ?? '', mt940_text: mt940Text }
      );
      setMt940Text('');
      setShowMt940(false);
      onNotify(`MT940 imported: ${res.report?.imported ?? 0} new lines, ${res.report?.duplicates ?? 0} duplicates`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setBusy(null);
    }
  };

  const selectedDriver = drivers.find((d) => d.manifest.slug === (driverSlug || detected?.matched_slug));

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 18 }}>
      {/* Top Row: Add Any German Bank (IBAN Auto-Detect) + Connected Bank Accounts */}
      <div className="kpi-grid">
        <div className="card card-pad col-6">
          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8, marginBottom: 12 }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
              <Plug size={16} style={{ color: 'var(--brand)' }} />
              <h3 className="card-title">Add Any German Bank (IBAN Auto-Detect)</h3>
            </div>
            <span className="badge badge-ok"><ShieldCheck size={12} /> HTTPS + ML-DSA-65</span>
          </div>

          <form onSubmit={(e) => void handleConnect(e)} style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
            <div style={{ display: 'grid', gridTemplateColumns: '1.3fr 1fr', gap: 8 }}>
              <div>
                <label className="field-label">German IBAN (auto-detects BLZ &amp; bank)</label>
                <input
                  className="input mono"
                  required
                  value={iban}
                  onChange={(e) => setIban(e.target.value)}
                  aria-label="DE02 1005 0000" placeholder="DE02 1005 0000 ..."
                />
              </div>
              <div>
                <label className="field-label">Account Label</label>
                <input
                  className="input"
                  value={label}
                  onChange={(e) => setLabel(e.target.value)}
                  aria-label="e.g. Commerzbank Hauptkonto" placeholder="e.g. Commerzbank Hauptkonto"
                />
              </div>
            </div>

            {detected && (
              <div style={{ padding: '8px 10px', borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--border)', fontSize: 12, display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 6 }}>
                <div>
                  <strong>Detected: {String(detected.bank_name)}</strong>
                  <span className="mono" style={{ marginLeft: 8, color: 'var(--ink-muted)' }}>
                    BLZ {detected.blz || '—'} · {detected.bic_hint || 'universal'}
                  </span>
                </div>
                <span className={`badge ${detected.iban_valid_checksum ? 'badge-ok' : 'badge-warn'}`}>
                  {detected.iban_valid_checksum ? 'IBAN Mod-97 OK' : 'Check digits unverified'}
                </span>
              </div>
            )}

            <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8 }}>
              <div>
                <label className="field-label">Bank Mini-Module (optional override)</label>
                <select className="select" value={driverSlug} onChange={(e) => setDriverSlug(e.target.value)}>
                  <option value="">Auto-detected ({detected?.matched_slug ?? 'de-sparkasse-berlin'})</option>
                  {drivers.map((d) => (
                    <option key={d.manifest.slug} value={d.manifest.slug}>
                      {d.manifest.name} ({d.manifest.slug})
                    </option>
                  ))}
                </select>
              </div>
              <div>
                <label className="field-label">Banking Rail</label>
                <select className="select" value={railKind} onChange={(e) => setRailKind(e.target.value)}>
                  <option value="fints_3_hbci">FinTS 3.0 / HBCI (PIN/TAN)</option>
                  <option value="aqbanking_bridge">AqBanking / Hibiscus Local Bridge (3,000+ DE Banks)</option>
                  <option value="ebics_3">EBICS 3.0 H005 (Corporate Treasury)</option>
                  <option value="psd2_open_banking">PSD2 Open Banking (OAuth2)</option>
                  <option value="file_import">CAMT.053 / MT940 File Import</option>
                </select>
              </div>
            </div>

            <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8 }}>
              <div>
                <label className="field-label">FinTS User-ID / EBICS Participant</label>
                <input className="input mono" value={userId} onChange={(e) => setUserId(e.target.value)} aria-label="Anmeldename / Legitimations-ID" placeholder="Anmeldename / Legitimations-ID" />
              </div>
              <div>
                <label className="field-label">Customer / Host-ID (optional)</label>
                <input className="input mono" value={customerId} onChange={(e) => setCustomerId(e.target.value)} aria-label="Field input" placeholder={selectedDriver?.manifest.ebics_host_id || 'CBKEBIX1 / Bankparameterblatt'} />
              </div>
            </div>

            <div>
              <label className="field-label">Endpoint Override (leave blank to use driver&rsquo;s verified HTTPS URL)</label>
              <input
                className="input mono"
                value={endpointOverride}
                onChange={(e) => setEndpointOverride(e.target.value)}
                aria-label="Field input" placeholder={
                  railKind === 'ebics_3'
                    ? selectedDriver?.manifest.ebics_url || 'https://.../ebicsweb/ebicsweb'
                    : selectedDriver?.manifest.fints_url || 'https://.../fints30'
                }
              />
            </div>

            <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap', padding: '8px 10px', borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)' }}>
              <label style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 12, fontWeight: 600 }}>
                <input type="checkbox" checked={preferGithub} onChange={(e) => setPreferGithub(e.target.checked)} />
                Auto-download mini-module from GitHub
              </label>
              <input
                className="input mono"
                style={{ flex: 1, minWidth: 160, fontSize: 11.5 }}
                value={githubRepo}
                onChange={(e) => setGithubRepo(e.target.value)}
                aria-label="owner/repo" placeholder="owner/repo"
              />
            </div>

            <button type="submit" className="btn btn-primary" disabled={busy !== null}>
              <CloudDownload size={15} /> Install Driver &amp; Connect Bank Account
            </button>
          </form>
        </div>

        <div className="card col-6">
          <div className="card-head">
            <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
              <Landmark size={16} style={{ color: 'var(--brand)' }} />
              <h3 className="card-title">Connected Bank Accounts ({connected.length})</h3>
            </div>
            <button type="button" className="btn btn-sm" onClick={() => setShowMt940((v) => !v)}>
              {showMt940 ? 'Close MT940' : 'Import MT940'}
            </button>
          </div>
          <div className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
            {showMt940 && (
              <form onSubmit={(e) => void importMt940(e)} style={{ display: 'flex', flexDirection: 'column', gap: 6, padding: 10, borderRadius: 'var(--radius-sm)', border: '1px solid var(--brand)', background: 'var(--surface-2)' }}>
                <textarea className="input mono" rows={4} required aria-label="Paste SWIFT MT940 statement (:20:, :60F:C...EUR..., :61:, :86:)" placeholder="Paste SWIFT MT940 statement (:20:, :60F:C...EUR..., :61:, :86:)..." value={mt940Text} onChange={(e) => setMt940Text(e.target.value)} />
                <button type="submit" className="btn btn-sm btn-primary" disabled={busy !== null}>Import MT940 into Ledger</button>
              </form>
            )}
            {connected.map((acc) => (
              <div key={acc.id} style={{ padding: 12, borderRadius: 'var(--radius-sm)', border: '1px solid var(--border)', background: 'var(--surface-2)' }}>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
                  <strong style={{ fontSize: 13.5 }}>{acc.account_label}</strong>
                  <div style={{ display: 'flex', gap: 6, alignItems: 'center' }}>
                    <span className="badge badge-ok mono">{acc.rail_kind}</span>
                    <button type="button" className="btn btn-sm" disabled={busy !== null} onClick={() => void syncRailNow(acc.id, acc.account_label)}>
                      {busy === `sync:${acc.id}` ? 'Syncing…' : 'Sync Now'}
                    </button>
                  </div>
                </div>
                <div className="mono" style={{ fontSize: 12, marginTop: 4 }}>
                  {acc.iban}, BLZ {acc.bank_code || '—'}, {acc.bic}
                </div>
                {acc.endpoint && (
                  <div className="mono" style={{ fontSize: 11, color: 'var(--ink-muted)', marginTop: 4, wordBreak: 'break-all' }}>
                    {acc.endpoint}
                  </div>
                )}
              </div>
            ))}
            {connected.length === 0 && (
              <div style={{ textAlign: 'center', padding: 24, color: 'var(--ink-muted)', fontSize: 13 }}>
                Paste your Commerzbank, Sparkasse, or any German IBAN on the left to connect.
              </div>
            )}
          </div>
        </div>
      </div>

      {/* Bottom: Swappable German Bank Mini-Module Store (14 Drivers) */}
      <div className="card card-pad">
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 8, marginBottom: 12 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <Building2 size={16} style={{ color: 'var(--brand)' }} />
            <h3 className="card-title">Swappable German Bank Mini-Modules ({drivers.length} Banks · GitHub-Syncable)</h3>
          </div>
          <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap' }}>
            <input className="input mono" style={{ width: 175, fontSize: 11.5 }} aria-label="Custom GitHub bank slug" placeholder="Custom GitHub bank slug..." value={customSlug} onChange={(e) => setCustomSlug(e.target.value)} />
            <button type="button" className="btn btn-sm" disabled={busy !== null || !customSlug.trim()} onClick={() => void installDriver(customSlug.trim(), true)}>
              <CloudDownload size={12} /> Fetch Signed Pack
            </button>
            <span className="badge badge-ok">
              <CheckCircle2 size={12} /> {drivers.filter((d) => d.installed).length} Installed
            </span>
          </div>
        </div>

        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(280px, 1fr))', gap: 10 }}>
          {drivers.map((d) => {
            const m = d.manifest;
            const isTier1 = m.tier === 'tier1_verified';
            return (
              <div
                key={m.slug}
                style={{
                  padding: 12,
                  borderRadius: 'var(--radius-sm)',
                  border: `1px solid ${d.installed ? 'var(--brand)' : 'var(--border)'}`,
                  background: d.installed ? 'var(--brand-soft)' : 'var(--surface-2)',
                  display: 'flex',
                  flexDirection: 'column',
                  justifyContent: 'space-between',
                  gap: 8,
                }}
              >
                <div>
                  <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 6 }}>
                    <strong style={{ fontSize: 13 }}>{m.name}</strong>
                    <span className={`badge ${d.installed ? 'badge-ok' : isTier1 ? 'badge-brand' : 'badge-neutral'}`}>
                      {d.installed ? `Installed (${d.source_kind})` : isTier1 ? 'Tier-1 DE' : m.primary_rail}
                    </span>
                  </div>
                  <div style={{ fontSize: 11.5, color: 'var(--ink-muted)', marginTop: 4 }}>{m.notes}</div>
                  <div className="mono" style={{ fontSize: 10.5, color: 'var(--ink-muted)', marginTop: 6, wordBreak: 'break-all' }}>
                    {m.fints_url || m.ebics_url || m.supported_rails.join(' · ')}
                  </div>
                </div>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 6 }}>
                  <span className="mono" style={{ fontSize: 10.5, color: 'var(--ink-muted)' }}>{m.slug}</span>
                  <div style={{ display: 'flex', gap: 6 }}>
                    <button
                      type="button"
                      className="btn btn-sm"
                      disabled={busy !== null}
                      onClick={() => void installDriver(m.slug, true)}
                      title="Download & verify latest bank.toml from GitHub"
                    >
                      <CloudDownload size={12} /> {d.installed ? 'Update' : 'GitHub'}
                    </button>
                    {d.installed && (
                      <button
                        type="button"
                        className="btn btn-sm"
                        disabled={busy !== null}
                        onClick={() => void removeDriver(m.slug)}
                        title="Remove bank mini-module"
                      >
                        <Trash2 size={12} />
                      </button>
                    )}
                  </div>
                </div>
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}
