import { useEffect, useMemo, useState } from 'react';
import type { BootstrapPayload } from '../../types';
import { postJson, uploadBinaryWithGuard } from '../../api';
import { useEscapeKey } from '../../hooks/useEscapeKey';

interface Props {
  data: BootstrapPayload;
  showNew: boolean;
  showMerge: boolean;
  showImport: boolean;
  onCloseNew: () => void;
  onCloseMerge: () => void;
  onCloseImport: () => void;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function ContactModals({
  data,
  showNew,
  showMerge,
  showImport,
  onCloseNew,
  onCloseMerge,
  onCloseImport,
  onRefresh,
  onNotify,
}: Props) {
  const venueOptions = useMemo(() => {
    const names = Array.from(new Set(data.venues.map((v) => v.venue_name).filter(Boolean)));
    return names.length > 0 ? names : [data.company.name || 'Main Location'];
  }, [data.venues, data.company.name]);

  const isHospitality = Boolean(
    data.modules?.allowed_routes?.includes('banquet') || data.modules?.allowed_routes?.includes('pos')
  );
  const segmentOptions = isHospitality
    ? ['Hochzeit', 'Firmenfeier', 'Stammgast', 'Lieferant']
    : ['Member', 'Partner', 'Client', 'Supplier'];
  const [name, setName] = useState('');
  const [email, setEmail] = useState('');
  const [phone, setPhone] = useState('');
  const [venue, setVenue] = useState(venueOptions[0]);
  const [seg, setSeg] = useState(segmentOptions[0]);
  useEffect(() => {
    if (!venueOptions.includes(venue)) setVenue(venueOptions[0]);
  }, [venueOptions, venue]);
  useEffect(() => {
    if (!segmentOptions.includes(seg)) setSeg(segmentOptions[0]);
  }, [isHospitality, seg]);
  const [sourceUtm, setSourceUtm] = useState('meta-ads');
  const [consent, setConsent] = useState(false);

  const [survivorId, setSurvivorId] = useState<number>(data.contacts[0]?.id ?? 0);
  const [loserId, setLoserId] = useState<number>(data.contacts[1]?.id ?? data.contacts[0]?.id ?? 0);
  useEffect(() => {
    if (data.contacts.length === 0) return;
    if (!data.contacts.some((c) => c.id === survivorId)) setSurvivorId(data.contacts[0].id);
    if (!data.contacts.some((c) => c.id === loserId)) {
      const alt = data.contacts.find((c) => c.id !== survivorId) ?? data.contacts[0];
      setLoserId(alt.id);
    }
  }, [data.contacts, survivorId, loserId]);
  const [importMode, setImportMode] = useState<'xlsx' | 'csv' | 'crm_json'>('xlsx');
  const [xlsxFile, setXlsxFile] = useState<File | null>(null);
  const [importing, setImporting] = useState(false);
  useEscapeKey(showNew || showMerge || showImport, () => {
    if (showNew) onCloseNew();
    if (showMerge) onCloseMerge();
    if (showImport) onCloseImport();
  });
  const [importText, setImportText] = useState(
    'name,email,phone,venue\nClara Lindner,clara@example.de,+4915111223344,Main Location\nTobias Brandt,tobias@example.de,+4917299887766,Main Location'
  );

  const handleCreate = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      await postJson('/api/v2/contacts', {
        name: name.trim(),
        email: email.trim(),
        phone: phone.trim(),
        source_utm: sourceUtm.trim(),
        promo_consent: consent,
        preferred_venue: venue,
        segment: seg,
        lead_score: 72,
      });
      setName('');
      setEmail('');
      setPhone('');
      onCloseNew();
      onNotify(`Contact '${name.trim()}' saved`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const handleMerge = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      await postJson('/api/v2/contacts/merge', { survivor_id: survivorId, loser_id: loserId });
      onCloseMerge();
      onNotify(`Merged contact #${loserId} into #${survivorId} (opt-out flags & tags preserved)`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const handleImport = async (e: React.FormEvent) => {
    e.preventDefault();
    setImporting(true);
    try {
      if (importMode === 'xlsx') {
        if (!xlsxFile) throw new Error('Choose an Excel (.xlsx) file first');
        const j = await uploadBinaryWithGuard<{ ok?: boolean; imported?: number; skipped?: number }>(
          '/api/v3/import/contacts.xlsx',
          await xlsxFile.arrayBuffer(),
          'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet',
        );
        setXlsxFile(null);
        onNotify(`Imported ${j.imported ?? 0} contacts from Excel${j.skipped ? ` (${j.skipped} skipped)` : ''}`);
      } else if (importMode === 'csv') {
        const res = await postJson<{ imported?: number }>('/api/v2/contacts/import-csv', { csv_text: importText });
        onNotify(`Imported ${res.imported ?? 0} contacts from CSV`);
      } else {
        const parsed = JSON.parse(importText) as Record<string, unknown>;
        const res = await postJson<{ report?: { contacts_imported: number; opportunities_imported: number } }>(
          '/api/v2/contacts/import-crm',
          parsed
        );
        onNotify(
          `Imported CRM bundle: ${res.report?.contacts_imported ?? 0} contacts, ${res.report?.opportunities_imported ?? 0} deals`
        );
      }
      onCloseImport();
      await onRefresh();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setImporting(false);
    }
  };

  return (
    <>
      {showNew && (
        <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label={isHospitality ? 'New Guest or Client Contact' : 'New Contact'}>
          <button type="button" className="modal-scrim" aria-label="Close dialog" onClick={onCloseNew} tabIndex={-1} />
          <div className="modal-card">
            <div className="card-head">
              <h3 className="card-title">{isHospitality ? 'New Guest / Client Contact' : 'New Contact'}</h3>
              <button type="button" className="btn btn-sm" onClick={onCloseNew}>Close</button>
            </div>
            <form onSubmit={handleCreate} className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div>
                <label className="field-label">Full name</label>
                <input className="input" aria-label="Full name" required value={name} onChange={(e) => setName(e.target.value)} />
              </div>
              <div className="form-grid-2">
                <div>
                  <label className="field-label">Email</label>
                  <input className="input" aria-label="Email" type="email" value={email} onChange={(e) => setEmail(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">Phone (E.164)</label>
                  <input className="input" aria-label="Phone E.164" placeholder="+49151..." value={phone} onChange={(e) => setPhone(e.target.value)} />
                </div>
              </div>
              <div className="form-grid-3">
                <div>
                  <label className="field-label">{isHospitality ? 'Venue' : 'Location'}</label>
                  <select className="select" aria-label={isHospitality ? 'Venue' : 'Location'} value={venue} onChange={(e) => setVenue(e.target.value)}>
                    {venueOptions.map((vn) => (
                      <option key={vn} value={vn}>{vn}</option>
                    ))}
                  </select>
                </div>
                <div>
                  <label className="field-label">Segment</label>
                  <select className="select" aria-label="Segment" value={seg} onChange={(e) => setSeg(e.target.value)}>
                    {segmentOptions.map((opt) => (
                      <option key={opt} value={opt}>{opt}</option>
                    ))}
                  </select>
                </div>
                <div>
                  <label className="field-label">UTM Source</label>
                  <input className="input" aria-label="UTM Source" value={sourceUtm} onChange={(e) => setSourceUtm(e.target.value)} />
                </div>
              </div>
              <label style={{ display: 'flex', alignItems: 'center', gap: 8, fontSize: 13 }}>
                <input type="checkbox" checked={consent} onChange={(e) => setConsent(e.target.checked)} />
                Recorded explicit DSGVO marketing consent
              </label>
              <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
                <button type="button" className="btn" onClick={onCloseNew}>Cancel</button>
                <button type="submit" className="btn btn-primary">Save Contact</button>
              </div>
            </form>
          </div>
        </div>
      )}

      {showMerge && (
        <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="Merge Duplicate Contacts">
          <button type="button" className="modal-scrim" aria-label="Close dialog" onClick={onCloseMerge} tabIndex={-1} />
          <div className="modal-card">
            <div className="card-head">
              <h3 className="card-title">Merge Duplicate Contacts</h3>
              <button type="button" className="btn btn-sm" onClick={onCloseMerge}>Close</button>
            </div>
            <form onSubmit={handleMerge} className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>
                Tags, deals, and Do-Not-Disturb preferences are strictly preserved on merge.
              </div>
              <div>
                <label className="field-label">Survivor (Keep)</label>
                <select className="select" aria-label="Survivor contact to keep" value={survivorId} onChange={(e) => setSurvivorId(Number(e.target.value))}>
                  {data.contacts.map((c) => (
                    <option key={c.id} value={c.id}>#{c.id} · {c.name} ({c.email_lower || c.phone_e164})</option>
                  ))}
                </select>
              </div>
              <div>
                <label className="field-label">Duplicate to Merge &amp; Absorb</label>
                <select className="select" aria-label="Duplicate contact to absorb" value={loserId} onChange={(e) => setLoserId(Number(e.target.value))}>
                  {data.contacts.map((c) => (
                    <option key={c.id} value={c.id}>#{c.id} · {c.name} ({c.email_lower || c.phone_e164})</option>
                  ))}
                </select>
              </div>
              <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
                <button type="button" className="btn" onClick={onCloseMerge}>Cancel</button>
                <button type="submit" className="btn btn-primary">Merge Contacts</button>
              </div>
            </form>
          </div>
        </div>
      )}

      {showImport && (
        <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="Import Contacts">
          <button type="button" className="modal-scrim" aria-label="Close dialog" onClick={onCloseImport} tabIndex={-1} />
          <div className="modal-card" style={{ maxWidth: 620 }}>
            <div className="card-head">
              <h3 className="card-title">Import Contacts (Excel .xlsx, CSV, or CRM JSON)</h3>
              <button type="button" className="btn btn-sm" onClick={onCloseImport}>Close</button>
            </div>
            <form onSubmit={handleImport} className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div className="seg-toggle" role="group" aria-label="Import format" style={{ width: 'fit-content', flexWrap: 'wrap' }}>
                <button type="button" aria-pressed={importMode === 'xlsx'} className={`seg-btn ${importMode === 'xlsx' ? 'active' : ''}`} onClick={() => setImportMode('xlsx')}>
                  Excel (.xlsx)
                </button>
                <button type="button" aria-pressed={importMode === 'csv'} className={`seg-btn ${importMode === 'csv' ? 'active' : ''}`} onClick={() => setImportMode('csv')}>
                  CSV
                </button>
                <button
                  type="button"
                  aria-pressed={importMode === 'crm_json'}
                  className={`seg-btn ${importMode === 'crm_json' ? 'active' : ''}`}
                  onClick={() => {
                    setImportMode('crm_json');
                    setImportText(
                      JSON.stringify(
                        {
                          contacts: [
                            { id: 'crm_101', firstName: 'Hannah', lastName: 'Koenig', email: 'hannah@example.de', phone: '+4917611223344', dnd: false, tags: ['VIP', 'Imported'] },
                          ],
                          opportunities: [
                            { id: 'opp_101', contactId: 'crm_101', name: isHospitality ? 'Corporate Event Koenig (90p)' : 'Annual Partnership Agreement', monetaryValue: 7200, status: 'open', stageName: 'Angebot' },
                          ],
                        },
                        null,
                        2
                      )
                    );
                  }}
                >
                  CRM Export JSON (v2)
                </button>
              </div>
              {importMode === 'xlsx' ? (
                <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                  <label htmlFor="contacts-xlsx-file" className="field-label">
                    Choose an Excel workbook (.xlsx) with columns like Name, E-Mail, Telefon, Quelle
                  </label>
                  <input
                    id="contacts-xlsx-file"
                    type="file"
                    accept=".xlsx,application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
                    className="input"
                    required
                    onChange={(e) => setXlsxFile(e.target.files?.[0] ?? null)}
                  />
                  <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
                    Matches German &amp; English column headers automatically and protects cells from spreadsheet formula injection.
                  </div>
                </div>
              ) : (
                <textarea
                  className="textarea mono"
                  aria-label="Contact import text payload"
                  style={{ minHeight: 180 }}
                  value={importText}
                  onChange={(e) => setImportText(e.target.value)}
                  required
                />
              )}
              <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
                <button type="button" className="btn" onClick={onCloseImport}>Cancel</button>
                <button type="submit" className="btn btn-primary" disabled={importing || (importMode === 'xlsx' && !xlsxFile)}>
                  {importing ? 'Importing…' : 'Import Now'}
                </button>
              </div>
            </form>
          </div>
        </div>
      )}
    </>
  );
}
