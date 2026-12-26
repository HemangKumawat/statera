import { useEffect, useState } from 'react';
import { Building2, CheckCircle2, CloudDownload, Landmark, Plug, ShieldCheck, Trash2 } from 'lucide-react';
import type { BankDriverStatusRow, BootstrapPayload } from '../../types';
import { getJson, postJson } from '../../api';
import { humanizeEnum } from '../../humanize';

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

  const isDeProd = data.fiscal_mode === 'de_prod';
  const [iban, setIban] = useState('DE02 1005 0000 0000 0000 01');
  const [label, setLabel] = useState('Main Operating Account');
  const [driverSlug, setDriverSlug] = useState('');
  const [railKind, setRailKind] = useState('aqbanking_bridge');
  const [endpointOverride, setEndpointOverride] = useState('');
  const [userId, setUserId] = useState('');
  const [customerId, setCustomerId] = useState('');
  const [preferGithub, setPreferGithub] = useState(false);
  const [githubRepo, setGithubRepo] = useState('');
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
    const controller = new AbortController();
    const timer = setTimeout(() => {
      void getJson<{ match?: IbanDetectResult }>(`/api/v3/banks/detect-iban?iban=${encodeURIComponent(iban)}`, { signal: controller.signal })
        .then((d) => {
          if (!controller.signal.aborted && d?.match) {
            setDetected(d.match);
            if (!driverSlug) {
              const rec = d.match.recommended_rail;
              setRailKind(isDeProd && (rec === 'fints_3_hbci' || rec === 'ebics_3') ? 'aqbanking_bridge' : rec);
            }
          }
        })
        .catch(() => {});
    }, 220);
    return () => {
      controller.abort();
      clearTimeout(timer);
    };
  }, [iban, driverSlug, isDeProd]);

  useEffect(() => {
    if (isDeProd && (railKind === 'fints_3_hbci' || railKind === 'ebics_3')) {
      setRailKind('aqbanking_bridge');
    }
  }, [isDeProd, railKind]);

  const handleConnect = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy('connect');
    try {
      const res = await postJson<{
        driver?: BankDriverStatusRow;
        account?: { account_label: string; bank_code: string; rail_kind: string };
        github_note?: string | null;
        live_bank_contacted?: boolean;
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
      const src = humanizeEnum(res.driver?.source_kind ?? 'bundled');
      const syncNote = res.live_bank_contacted
        ? 'live bank verified'
        : 'rail configured (use AqBanking bridge or CAMT.053/MT940 import to sync statements)';
      onNotify(
        `Saved ${res.account?.account_label ?? 'bank'} (BLZ ${res.account?.bank_code ?? ''}) via ${res.driver?.manifest.slug ?? ''} [${src} · ${syncNote}]`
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
      onNotify(`Installed bank mini-module "${slug}" (${humanizeEnum(res.driver?.source_kind ?? 'bundled')})`);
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
            <span className="badge badge-ok"><ShieldCheck size={12} /> Verified HTTPS</span>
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
                  aria-label="German IBAN" placeholder="DE02 1005 0000 ..."
                />
              </div>
              <div>
                <label className="field-label">Account Label</label>
                <input
                  className="input"
                  value={label}
                  onChange={(e) => setLabel(e.target.value)}
                  aria-label="Bank account label" placeholder="e.g. Commerzbank Hauptkonto"
                />
              </div>
            </div>

            {detected && (
              <div style={{ padding: '8px 10px', borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--border)', fontSize: 12, display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 6 }}>
                <div>
                  <strong>Detected: {String(detected.bank_name)}</strong>
                  <span className="mono" style={{ marginInlineStart: 8, color: 'var(--ink-muted)' }}>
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
                <select className="select" aria-label="Bank mini-module driver" value={driverSlug} onChange={(e) => setDriverSlug(e.target.value)}>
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
                <select className="select" aria-label="Banking rail protocol" value={railKind} onChange={(e) => setRailKind(e.target.value)}>
                  <option value="aqbanking_bridge">AqBanking / Hibiscus Local Bridge (Recommended · 3,000+ DE Banks)</option>
                  <option value="file_import">CAMT.053 / MT940 File Import (All DE Banks)</option>
                  <option value="psd2_open_banking">PSD2 Open Banking (OAuth2)</option>
                  {!isDeProd && <option value="fints_3_hbci">FinTS 3.0 / HBCI (Sandbox only — use AqBanking in Production)</option>}
                  {!isDeProd && <option value="ebics_3">EBICS 3.0 H005 (Sandbox only — use AqBanking in Production)</option>}
                </select>
              </div>
            </div>

            <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8 }}>
              <div>
                <label className="field-label">{railKind === 'aqbanking_bridge' ? 'Bridge Account / User-ID (optional)' : 'Account Login / Participant ID'}</label>
                <input className="input mono" value={userId} onChange={(e) => setUserId(e.target.value)} aria-label="Account login or user ID" placeholder="Anmeldename / Legitimations-ID" />
              </div>
              <div>
                <label className="field-label">Customer / Host-ID (optional)</label>
                <input className="input mono" value={customerId} onChange={(e) => setCustomerId(e.target.value)} aria-label="Customer or host ID" placeholder={railKind === 'ebics_3' ? (selectedDriver?.manifest.ebics_host_id || 'Host-ID') : 'Customer-ID (optional)'} />
              </div>
            </div>

            <details style={{ padding: '8px 10px', borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)' }}>
              <summary style={{ cursor: 'pointer', fontSize: 12, fontWeight: 600, color: 'var(--ink-secondary)' }}>
                Advanced: Custom bank endpoint &amp; GitHub driver source
              </summary>
              <div style={{ display: 'flex', flexDirection: 'column', gap: 8, marginTop: 8 }}>
                <div>
                  <label className="field-label">
                    {railKind === 'aqbanking_bridge'
                      ? 'Local AqBanking / Hibiscus Bridge URL (optional, loopback only)'
                      : railKind === 'file_import'
                        ? 'Endpoint (not required for CAMT.053 / MT940 file import)'
                        : 'Endpoint Override (optional)'}
                  </label>
                  <input
                    className="input mono"
                    value={endpointOverride}
                    onChange={(e) => setEndpointOverride(e.target.value)}
                    aria-label="Banking endpoint override"
                    placeholder={
                      railKind === 'aqbanking_bridge'
                        ? 'http://127.0.0.1:8090/aqbanking (or leave blank)'
                        : railKind === 'file_import'
                          ? 'Not used for file import'
                          : railKind === 'ebics_3'
                            ? selectedDriver?.manifest.ebics_url || 'https://.../ebicsweb/ebicsweb'
                            : selectedDriver?.manifest.fints_url || 'https://.../fints30'
                    }
                  />
                </div>
                <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                  <label style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 12, fontWeight: 600 }}>
                    <input type="checkbox" checked={preferGithub} onChange={(e) => setPreferGithub(e.target.checked)} />
                    Auto-download mini-module from GitHub
                  </label>
                  <input
                    className="input mono"
                    style={{ flex: 1, minWidth: 160, fontSize: 11.5 }}
                    value={githubRepo}
                    onChange={(e) => setGithubRepo(e.target.value)}
                    aria-label="GitHub bank driver repository" placeholder="owner/repo"
                  />
                </div>
              </div>
            </details>

            <button type="submit" className="btn btn-primary" disabled={busy !== null}>
              <CloudDownload size={15} /> Install Driver &amp; Configure Bank Account
            </button>
          </form>
        </div>

        <div className="card col-6">
          <div className="card-head">
            <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
              <Landmark size={16} style={{ color: 'var(--brand)' }} />
              <h3 className="card-title">Configured Bank Accounts ({connected.length})</h3>
            </div>
            <button type="button" className="btn btn-sm" onClick={() => setShowMt940((v) => !v)}>
              {showMt940 ? 'Close MT940' : 'Import MT940'}
            </button>
          </div>
          <div className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
            {showMt940 && (
              <form onSubmit={(e) => void importMt940(e)} style={{ display: 'flex', flexDirection: 'column', gap: 6, padding: 10, borderRadius: 'var(--radius-sm)', border: '1px solid var(--brand)', background: 'var(--surface-2)' }}>
                <input
                  type="file"
                  accept=".sta,.mt940,.txt"
                  className="input"
                  aria-label="Upload MT940 file"
                  onChange={(e) => {
                    const f = e.target.files?.[0];
                    if (f) void f.text().then((txt) => setMt940Text(txt));
                  }}
                />
                <textarea className="input mono" rows={4} required aria-label="Paste or upload SWIFT MT940 statement" placeholder="Upload a .sta/.mt940 file above or paste SWIFT MT940 statement (:20:, :60F:, :61:, :86:)..." value={mt940Text} onChange={(e) => setMt940Text(e.target.value)} />
                <button type="submit" className="btn btn-sm btn-primary" disabled={busy !== null}>Import MT940 into Ledger</button>
              </form>
            )}
            {connected.map((acc) => (
              <div key={acc.id} style={{ padding: 12, borderRadius: 'var(--radius-sm)', border: '1px solid var(--border)', background: 'var(--surface-2)' }}>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
                  <strong style={{ fontSize: 13.5 }}>{acc.account_label}</strong>
                  <div style={{ display: 'flex', gap: 6, alignItems: 'center' }}>
                    <span className="badge badge-ok">{humanizeEnum(acc.rail_kind)}</span>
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

      {/* Bottom: Swappable German Bank Mini-Module Store (15 Drivers) */}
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
                      {d.installed ? `Installed (${humanizeEnum(d.source_kind)})` : isTier1 ? 'Tier-1 DE' : humanizeEnum(m.primary_rail)}
                    </span>
                  </div>
                  <div style={{ fontSize: 11.5, color: 'var(--ink-muted)', marginTop: 4 }}>{m.notes}</div>
                  <div className="mono" style={{ fontSize: 10.5, color: 'var(--ink-muted)', marginTop: 6, wordBreak: 'break-all' }}>
                    {m.fints_url || m.ebics_url || m.supported_rails.map((r) => humanizeEnum(r)).join(' · ')}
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
                        aria-label={`Remove ${m.slug} bank driver`}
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
