import { useCallback, useEffect, useRef, useState } from 'react';
import { Atom, Download, FileJson, FlaskConical, Lock, Microscope, Plug, ShieldAlert } from 'lucide-react';
import { getJson, humanizeEnum, postJson } from '../api';
import { ReorderableSectionGrid, type ReorderableBox } from './ReorderableSectionGrid';

interface SciExperiment {
  id: number;
  eln_code: string;
  title: string;
  project_ref: string;
  author_orcid: string;
  status: string;
  body_markdown: string;
  content_sha3_256: string;
  signed_at: string;
  witness_email: string;
}

interface SciBooking {
  id: number;
  instrument_ref: string;
  place_name: string;
  user_email: string;
  grant_ref: string;
  safety_briefing_ok: boolean;
  booking_mode: string;
  billable_minutes: number;
  total_cents: number;
  status: string;
}

interface SciChemical {
  id: number;
  substance_name: string;
  cas_number: string;
  ghs_pictograms: string[];
  h_statements: string[];
  signal_word: string;
  cmr_category: string;
  trgs510_storage_class: string;
  quantity_value: string;
  quantity_unit: string;
  work_area: string;
  sds_document_ref: string;
}

interface SciSample {
  id: number;
  sample_uid: string;
  sample_kind: string;
  project_ref: string;
  biosafety_level: string;
  freezer_id: string;
  box_id: string;
  grid_coord: string;
  storage_temp_c: number;
}

interface SciDatasetRun {
  id: number;
  run_uid: string;
  grant_ref: string;
  instrument_ref: string;
  sample_uid: string;
  source_format: string;
  original_filename: string;
  canonical_rel_path: string;
  derived_zarr_path: string;
  ingest_state: string;
  quarantine_reason: string;
  retention_until: string;
}

interface SciHook {
  id: number;
  slug: string;
  display_name: string;
  place_scope: string;
  hook_point: string;
  cartridge_slug: string;
  enabled: boolean;
}

interface SciOverview {
  experiments: SciExperiment[];
  bookings: SciBooking[];
  chemicals: SciChemical[];
  samples: SciSample[];
  dataset_runs: SciDatasetRun[];
  extension_hooks: SciHook[];
  trgs510_warnings: string[];
  signed_eln_count: number;
  quarantined_runs_count: number;
  total_billable_cents: number;
}

interface Props {
  reorganiseMode?: boolean;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function ScienceLabPanel({ reorganiseMode = false, onNotify }: Props) {
  const [ov, setOv] = useState<SciOverview | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadErr, setLoadErr] = useState('');
  const reqIdRef = useRef(0);
  const ctrlRef = useRef<AbortController | null>(null);
  const [manifestJson, setManifestJson] = useState('');
  const [instRef, setInstRef] = useState('ZEISS-LSM980');
  const [rawFile, setRawFile] = useState('[G:DFG-SFB1444][S:SMP-ACTIN-C04]_airyscan.czi');
  const [hookSlug, setHookSlug] = useState('');
  const [hookName, setHookName] = useState('');
  const [hookPoint, setHookPoint] = useState('on_file_staged');
  const [hookScope, setHookScope] = useState('microscopy');
  const [hookCartridge, setHookCartridge] = useState('sci-microscopy-omero-zarr');
  const [elnTitle, setElnTitle] = useState('');
  const [elnGrant, setElnGrant] = useState('DFG-SFB1444');
  const [elnBody, setElnBody] = useState('');
  const [chemName, setChemName] = useState('');
  const [chemCas, setChemCas] = useState('64-17-5');
  const [chemTrgs, setChemTrgs] = useState('3');
  const [chemSds, setChemSds] = useState(() => `SDS-${new Date().getFullYear()}`);
  const [sampleUid, setSampleUid] = useState('');
  const [sampleFreezer, setSampleFreezer] = useState('ULT-80-A');
  const [bookInst, setBookInst] = useState('ZEISS-LSM980');
  const [bookGrant, setBookGrant] = useState('DFG-SFB1444');
  const [bookMins, setBookMins] = useState(90);
  const [safetyBriefingOk, setSafetyBriefingOk] = useState(false);

  const load = useCallback(async (signal?: AbortSignal) => {
    const reqId = ++reqIdRef.current;
    ctrlRef.current?.abort();
    const ac = signal ? null : new AbortController();
    ctrlRef.current = ac;
    const effSignal = signal ?? ac?.signal;
    setLoading(true); setLoadErr('');
    try {
      const res = await getJson<{ overview: SciOverview }>('/api/v3/science/overview', { signal: effSignal });
      if (effSignal?.aborted || reqId !== reqIdRef.current) return;
      setOv(res.overview);
    } catch (e) {
      if (effSignal?.aborted || reqId !== reqIdRef.current || (e instanceof DOMException && e.name === 'AbortError')) return;
      setLoadErr(String(e)); onNotify(String(e), true);
    } finally { if (!effSignal?.aborted && reqId === reqIdRef.current) setLoading(false); }
  }, [onNotify]);

  useEffect(() => {
    const ac = new AbortController();
    void load(ac.signal);
    const onTopic = (ev: Event) => {
      const t = (ev as CustomEvent<string>).detail;
      if (t === 'science_lab' || t === 'reconnect') void load();
    };
    window.addEventListener('statera:live-topic', onTopic);
    return () => { reqIdRef.current += 1; ac.abort(); ctrlRef.current?.abort(); detailCtrlRef.current?.abort(); window.removeEventListener('statera:live-topic', onTopic); };
  }, [load]);

  const addExperiment = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!elnTitle.trim()) return;
    try {
      await postJson('/api/v3/science/experiments', {
        eln_code: `ELN-${Date.now().toString().slice(-6)}`,
        title: elnTitle.trim(),
        project_ref: elnGrant.trim(),
        body_markdown: elnBody.trim() || 'Protocol logged.',
      });
      setElnTitle(''); setElnBody(''); onNotify('Created ELN experiment draft'); await load();
    } catch (err) { onNotify(String(err), true); }
  };

  const addChemical = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!chemName.trim()) return;
    try {
      await postJson('/api/v3/science/chemicals', {
        substance_name: chemName.trim(), cas_number: chemCas.trim(), trgs510_storage_class: chemTrgs,
        quantity_value: '500', quantity_unit: 'mL', work_area: 'Wet Lab 2B',
        sds_document_ref: chemSds.trim() || `SDS-${new Date().getFullYear()}`,
      });
      setChemName(''); onNotify('Added chemical to § 6 Abs. 12 Gefahrstoffkataster'); await load();
    } catch (err) { onNotify(String(err), true); }
  };

  const addSample = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!sampleUid.trim()) return;
    try {
      await postJson('/api/v3/science/samples', {
        sample_uid: sampleUid.trim(), sample_kind: 'cell_line', project_ref: elnGrant.trim(),
        biosafety_level: 'S1', freezer_id: sampleFreezer.trim(), box_id: 'B01', grid_coord: 'A1', storage_temp_c: -80,
      });
      setSampleUid(''); onNotify('Logged Cryo sample aliquot'); await load();
    } catch (err) { onNotify(String(err), true); }
  };

  const addBooking = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      const now = new Date();
      const end = new Date(now.getTime() + Math.max(15, bookMins) * 60_000);
      await postJson('/api/v3/science/bookings', {
        instrument_ref: bookInst.trim(), place_name: 'Microscopy Core', grant_ref: bookGrant.trim(),
        booking_mode: 'unassisted', safety_briefing_ok: safetyBriefingOk,
        slot_start_utc: now.toISOString(), slot_end_utc: end.toISOString(),
        billable_minutes: bookMins, rate_cents_per_hr: 6000,
      });
      setSafetyBriefingOk(false);
      onNotify(`Booked ${bookInst} (${bookMins}m)`); await load();
    } catch (err) { onNotify(String(err), true); }
  };

  const runAutoSort = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      const res = await postJson<{ decision: { ingest_state: string; canonical_rel_path: string } }>(
        '/api/v3/science/datasets/autosort',
        { instrument_ref: instRef, original_filename: rawFile, size_bytes: 512_000_000 }
      );
      onNotify(`Auto-sorted (${humanizeEnum(res.decision.ingest_state)}): ${res.decision.canonical_rel_path}`);
      await load();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const signEln = async (id: number) => {
    try { const res = await postJson<{ content_sha3_256: string }>(`/api/v3/science/experiments/${id}/sign`, {}); onNotify(`ELN #${id} immutably locked (Fingerprint ${res.content_sha3_256.slice(0, 14)})`); await load(); }
    catch (err) { onNotify(String(err), true); }
  };

  const detailCtrlRef = useRef<AbortController | null>(null);
  const showManifest = async (id: number) => {
    detailCtrlRef.current?.abort();
    const ac = new AbortController(); detailCtrlRef.current = ac;
    try {
      const res = await getJson<Record<string, unknown>>(`/api/v3/science/datasets/${id}/manifest.json`, { signal: ac.signal });
      if (!ac.signal.aborted) setManifestJson(JSON.stringify(res, null, 2));
    } catch (err) {
      if (ac.signal.aborted || (err instanceof DOMException && err.name === 'AbortError')) return;
      onNotify(String(err), true);
    }
  };

  const registerHook = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      await postJson('/api/v3/science/hooks', {
        slug: hookSlug,
        display_name: hookName,
        place_scope: hookScope,
        hook_point: hookPoint,
        cartridge_slug: hookCartridge,
      });
      setHookSlug('');
      setHookName('');
      onNotify('Registered future Science Lab add-on hook slot');
      await load();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  if (loading && !ov) return <div className="skeleton" style={{ height: 340 }} />;
  if (!ov) {
    return (
      <div role="alert" className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
        <strong>Science Lab overview unavailable</strong>
        <span style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>{loadErr || 'Could not load lab telemetry.'}</span>
        <div><button type="button" className="btn btn-sm btn-primary" onClick={() => void load()}>Retry</button></div>
      </div>
    );
  }

  const boxes: ReorderableBox[] = [
    {
      id: 'autosort',
      title: 'Auto-Sorting Instrument Data Pipeline (.czi / .lif / .nd2 / .ome.zarr / .h5 / .nxs)',
      badge: `${ov.dataset_runs.length} runs, ${ov.quarantined_runs_count} quarantine, DFG 10y WORM`,
      span: 'full',
      render: () => (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          <form onSubmit={runAutoSort} style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
            <input className="input" style={{ width: 170 }} value={instRef} onChange={(e) => setInstRef(e.target.value)} aria-label="Instrument" placeholder="Instrument" required />
            <input className="input mono" style={{ flex: 1, minWidth: 260 }} value={rawFile} onChange={(e) => setRawFile(e.target.value)} aria-label="[G:DFG-ID][S:SAMPLE]_scan.czi or untagged.lif" placeholder="[G:DFG-ID][S:SAMPLE]_scan.czi or untagged.lif" required />
            <button type="submit" className="btn btn-sm btn-primary" data-testid="sci-autosort-btn">
              <Microscope size={13} /> Auto-Sort Raw File
            </button>
          </form>
          <div style={{ overflowX: 'auto' }}>
            <table className="table">
              <thead>
                <tr><th>Run / Format</th><th>Instrument</th><th>Canonical FAIR Path / Quarantine</th><th>DFG Lock</th><th>RO-Crate</th></tr>
              </thead>
              <tbody>
                {ov.dataset_runs.map((r) => (
                  <tr key={r.id}>
                    <td><strong className="mono">{r.run_uid}</strong> <span className="pill">{r.source_format}</span></td>
                    <td>{r.instrument_ref}</td>
                    <td className="mono" style={{ fontSize: 11.5 }}>
                      <div>{r.canonical_rel_path}</div>
                      {r.derived_zarr_path && <div style={{ color: 'var(--ok)' }}>↳ {r.derived_zarr_path}</div>}
                      {r.quarantine_reason && <div style={{ color: 'var(--warn)' }}>⚠ {r.quarantine_reason}</div>}
                    </td>
                    <td><span className={`pill ${r.ingest_state === 'quarantined' ? 'warn' : 'ok'}`}>{humanizeEnum(r.ingest_state)}</span> <span className="mono" style={{ fontSize: 11 }}>{r.retention_until}</span></td>
                    <td>
                      <button type="button" className="btn btn-sm" onClick={() => void showManifest(r.id)} data-testid={`sci-manifest-${r.id}`}>
                        <FileJson size={12} /> FAIR JSON
                      </button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          {manifestJson && (
            <pre className="mono" style={{ margin: 0, padding: 10, borderRadius: 8, background: 'var(--surface-2)', fontSize: 11, maxHeight: 190, overflow: 'auto' }}>
              {manifestJson}
            </pre>
          )}
        </div>
      ),
    },
    {
      id: 'eln',
      title: 'Electronic Lab Notebook (ELN · Witnessed Integrity Lock)',
      badge: `${ov.signed_eln_count}/${ov.experiments.length} locked`,
      span: 'half',
      render: () => (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          {ov.experiments.map((ex) => (
            <div key={ex.id} style={{ padding: 10, borderRadius: 8, border: '1px solid var(--border)', background: 'var(--surface-2)' }}>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
                <strong><Atom size={13} style={{ verticalAlign: 'middle' }} /> {ex.eln_code} · {ex.project_ref}</strong>
                <span className={`pill ${ex.status === 'signed_locked' ? 'ok' : 'warn'}`}>{humanizeEnum(ex.status)}</span>
              </div>
              <div style={{ fontWeight: 600, fontSize: 13, marginTop: 4 }}>{ex.title}</div>
              <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginTop: 3 }}>{ex.body_markdown}</div>
              <div className="mono" style={{ fontSize: 11, color: 'var(--ink-muted)', marginTop: 5, display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 6 }}>
                <span>Fingerprint {ex.content_sha3_256.slice(0, 14)} {ex.witness_email ? `· Witness: ${ex.witness_email}` : ''}</span>
                {ex.status !== 'signed_locked' && (
                  <button type="button" className="btn btn-sm btn-primary" onClick={() => void signEln(ex.id)}>
                    <Lock size={11} /> Sign &amp; Lock ELN
                  </button>
                )}
              </div>
            </div>
          ))}
          <form onSubmit={addExperiment} style={{ display: 'flex', flexDirection: 'column', gap: 6, paddingTop: 8, borderTop: '1px solid var(--border)' }} data-testid="sci-create-eln-form">
            <div style={{ display: 'flex', gap: 6 }}>
              <input className="input" style={{ flex: 1 }} value={elnTitle} onChange={(e) => setElnTitle(e.target.value)} aria-label="New ELN experiment title" placeholder="New ELN experiment title" required />
              <input className="input mono" style={{ width: 135 }} value={elnGrant} onChange={(e) => setElnGrant(e.target.value)} aria-label="DFG/BMBF ref" placeholder="DFG/BMBF ref" />
            </div>
            <div style={{ display: 'flex', gap: 6 }}>
              <input className="input" style={{ flex: 1 }} value={elnBody} onChange={(e) => setElnBody(e.target.value)} aria-label="Protocol notes / parameters" placeholder="Protocol notes / parameters..." />
              <button type="submit" className="btn btn-sm btn-primary">+ New ELN</button>
            </div>
          </form>
        </div>
      ),
    },
    {
      id: 'hazmat',
      title: 'Gefahrstoffkataster (GefStoffV § 6 Abs. 12 / TRGS 510) & Cryo LIMS',
      badge: `${ov.chemicals.length} chemicals · ${ov.samples.length} cryo`,
      span: 'half',
      render: () => (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
            <span style={{ fontSize: 12, color: 'var(--ink-muted)' }}>Statutory German lab chemical register + TRGS 510 cabinet checks</span>
            <a className="btn btn-sm" href="/api/v3/science/gefahrstoffkataster.csv" download>
              <Download size={12} /> Export § 6 Abs. 12 CSV
            </a>
          </div>
          {ov.trgs510_warnings.map((w) => (
            <div key={w} style={{ padding: 8, borderRadius: 6, border: '1px solid var(--danger)', fontSize: 12, display: 'flex', gap: 6, alignItems: 'center' }}>
              <ShieldAlert size={14} style={{ color: 'var(--danger)' }} /> {w}
            </div>
          ))}
          {ov.chemicals.map((c) => (
            <div key={c.id} style={{ padding: 9, borderRadius: 8, border: '1px solid var(--border)', fontSize: 12 }}>
              <div style={{ display: 'flex', justifyContent: 'space-between', gap: 6 }}>
                <strong><FlaskConical size={12} /> {c.substance_name}</strong>
                <span className="mono">TRGS {c.trgs510_storage_class} · {c.quantity_value} {c.quantity_unit}</span>
              </div>
              <div style={{ color: 'var(--ink-muted)', marginTop: 2 }}>
                CAS {c.cas_number}, {c.work_area}, {c.ghs_pictograms.join(', ')} {c.cmr_category !== 'none' ? `· CMR ${c.cmr_category} (40y log)` : ''}
              </div>
            </div>
          ))}
          <form onSubmit={addChemical} style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
            <input className="input" style={{ flex: 1, minWidth: 130 }} value={chemName} onChange={(e) => setChemName(e.target.value)} aria-label="Chemical name" placeholder="Chemical name" required />
            <input className="input mono" style={{ width: 95 }} value={chemCas} onChange={(e) => setChemCas(e.target.value)} aria-label="CAS" placeholder="CAS" />
            <input className="input mono" style={{ width: 70 }} value={chemTrgs} onChange={(e) => setChemTrgs(e.target.value)} aria-label="TRGS storage class" placeholder="TRGS" title="TRGS 510 Lagerklasse" />
            <input className="input mono" style={{ width: 108 }} value={chemSds} onChange={(e) => setChemSds(e.target.value)} aria-label="Safety data sheet reference" placeholder="SDS ref" />
            <button type="submit" className="btn btn-sm btn-primary">+ Chemical</button>
          </form>
          <div style={{ borderTop: '1px solid var(--border)', paddingTop: 8, display: 'flex', flexDirection: 'column', gap: 6 }}>
            <strong style={{ fontSize: 12 }}>Cryo Freezers &amp; Dewars</strong>
            {ov.samples.map((s) => (
              <div key={s.id} className="mono" style={{ fontSize: 11.5, display: 'flex', justifyContent: 'space-between' }}>
                <span>{s.sample_uid} ({humanizeEnum(s.sample_kind)}, {s.biosafety_level})</span>
                <span>{s.freezer_id} · {s.box_id}:{s.grid_coord} ({s.storage_temp_c}°C)</span>
              </div>
            ))}
            <form onSubmit={addSample} style={{ display: 'flex', gap: 6, flexWrap: 'wrap', marginTop: 4 }}>
              <input className="input mono" style={{ flex: 1, minWidth: 130 }} value={sampleUid} onChange={(e) => setSampleUid(e.target.value)} aria-label="Sample UID (e.g. SMP-HELA-09)" placeholder="Sample UID (e.g. SMP-HELA-09)" required />
              <input className="input mono" style={{ width: 115 }} value={sampleFreezer} onChange={(e) => setSampleFreezer(e.target.value)} aria-label="Freezer ID" placeholder="Freezer ID" />
              <button type="submit" className="btn btn-sm btn-primary">+ Sample</button>
            </form>
          </div>
        </div>
      ),
    },
    {
      id: 'bookings-hooks',
      title: 'OpenIRIS Core-Facility Bookings & Future Lab Add-On Hook Slots (x_sci.*)',
      badge: `€${(ov.total_billable_cents / 100).toFixed(2)} Drittmittel · ${ov.extension_hooks.length} hooks`,
      span: 'full',
      render: () => (
        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(320px, 1fr))', gap: 14 }}>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
            <strong style={{ fontSize: 13 }}>Safety-Gated Instrument Bookings</strong>
            {ov.bookings.map((b) => (
              <div key={b.id} style={{ padding: 10, borderRadius: 8, border: '1px solid var(--border)', background: 'var(--surface-2)', fontSize: 12 }}>
                <div style={{ display: 'flex', justifyContent: 'space-between' }}>
                  <strong>{b.instrument_ref}</strong>
                  <span className="pill ok">€{(b.total_cents / 100).toFixed(2)} · {b.grant_ref}</span>
                </div>
                <div style={{ color: 'var(--ink-muted)', marginTop: 2 }}>
                  {b.place_name} · {b.user_email} ({humanizeEnum(b.booking_mode)}, {b.billable_minutes}m) · {b.safety_briefing_ok ? 'Safety Cert OK' : 'Safety Induction Pending'}
                </div>
              </div>
            ))}
            <form onSubmit={addBooking} style={{ display: 'flex', gap: 6, flexWrap: 'wrap', marginTop: 4 }}>
              <input className="input" style={{ flex: 1, minWidth: 130 }} value={bookInst} onChange={(e) => setBookInst(e.target.value)} aria-label="Instrument" placeholder="Instrument" required />
              <input className="input mono" style={{ width: 125 }} value={bookGrant} onChange={(e) => setBookGrant(e.target.value)} aria-label="Grant ref" placeholder="Grant ref" />
              <input className="input" style={{ width: 72 }} type="number" min={15} max={1440} value={bookMins} onChange={(e) => setBookMins(Number(e.target.value))} aria-label="Booking duration in minutes" title="Minutes" />
              <label style={{ display: 'inline-flex', alignItems: 'center', gap: 5, fontSize: 11.5, cursor: 'pointer' }}>
                <input type="checkbox" checked={safetyBriefingOk} onChange={(e) => setSafetyBriefingOk(e.target.checked)} />
                Safety briefing completed
              </label>
              <button type="submit" className="btn btn-sm btn-primary" disabled={!safetyBriefingOk}>Book Slot</button>
            </form>
          </div>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
            <strong style={{ fontSize: 13, display: 'flex', alignItems: 'center', gap: 6 }}><Plug size={13} /> Extensible University / Lab Add-On Hooks (x_sci.*)</strong>
            {ov.extension_hooks.map((h) => (
              <div key={h.id} style={{ padding: 8, borderRadius: 8, border: '1px solid var(--border)', fontSize: 12, display: 'flex', justifyContent: 'space-between', gap: 6 }}>
                <div>
                  <strong>{h.display_name}</strong>
                  <div className="mono" style={{ fontSize: 11, color: 'var(--ink-muted)' }}>{humanizeEnum(h.hook_point)}, scope: {humanizeEnum(h.place_scope)}, {h.cartridge_slug}</div>
                </div>
                <span className={`pill ${h.enabled ? 'ok' : 'warn'}`}>{h.enabled ? 'armed' : 'paused'}</span>
              </div>
            ))}
            <form onSubmit={registerHook} style={{ display: 'flex', gap: 6, flexWrap: 'wrap', marginTop: 4 }}>
              <input className="input" style={{ width: 120 }} value={hookSlug} onChange={(e) => setHookSlug(e.target.value)} aria-label="hook-slug" placeholder="hook-slug" required />
              <input className="input" style={{ flex: 1, minWidth: 130 }} value={hookName} onChange={(e) => setHookName(e.target.value)} aria-label="Future lab add-on name" placeholder="Future lab add-on name" required />
              <select className="select" aria-label="Lab extension cartridge" style={{ width: 165 }} value={hookCartridge} onChange={(e) => setHookCartridge(e.target.value)}>
                <option value="sci-microscopy-omero-zarr">sci-microscopy-omero-zarr</option>
                <option value="sci-eln-experiments">sci-eln-experiments</option>
                <option value="sci-core-facility-billing">sci-core-facility-billing</option>
                <option value="sci-gefahrstoff-lims">sci-gefahrstoff-lims</option>
                <option value="sci-cryo-sample-biobank">sci-cryo-sample-biobank</option>
                <option value="sci-fair-dfg-archive">sci-fair-dfg-archive</option>
                <option value="sci-hpc-beamline-runs">sci-hpc-beamline-runs</option>
              </select>
              <select className="select" aria-label="Lab facility scope" style={{ width: 130 }} value={hookScope} onChange={(e) => setHookScope(e.target.value)}>
                <option value="microscopy">Microscopy</option><option value="wet_lab">Wet Lab</option>
                <option value="cleanroom">Cleanroom</option><option value="hpc">HPC</option><option value="all">All Places</option>
              </select>
              <select className="select" aria-label="Lab hook trigger point" style={{ width: 160 }} value={hookPoint} onChange={(e) => setHookPoint(e.target.value)}>
                <option value="on_file_staged">On File Staged</option><option value="on_dataset_sorted">On Dataset Sorted</option>
                <option value="on_booking_gate_check">On Booking Gate Check</option><option value="on_hazard_intake_check">On Hazard Intake Check</option>
              </select>
              <button type="submit" className="btn btn-sm btn-primary">Register Slot</button>
            </form>
          </div>
        </div>
      ),
    },
  ];

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 14 }} data-testid="science-lab-panel">
      {loadErr && (
        <div role="alert" className="card card-pad" style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 10, borderColor: 'var(--danger)' }}>
          <span style={{ fontSize: 12.5 }}>{loadErr}</span>
          <button type="button" className="btn btn-sm btn-primary" onClick={() => void load()}>Retry</button>
        </div>
      )}
      <ReorderableSectionGrid scopeKey="science-lab-os" boxes={boxes} reorganiseMode={reorganiseMode} />
    </div>
  );
}
