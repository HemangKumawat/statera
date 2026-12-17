import { useMemo, useState } from 'react';
import type { BootstrapPayload } from '../../types';
import { postJson } from '../../api';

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
    return names.length > 0 ? names : ['Seeblick Pavillon', 'Kaminhaus Bistro', 'Ecklokal Nord'];
  }, [data.venues]);

  const [name, setName] = useState('');
  const [email, setEmail] = useState('');
  const [phone, setPhone] = useState('');
  const [venue, setVenue] = useState(venueOptions[0]);
  const [seg, setSeg] = useState('Hochzeit');
  const [sourceUtm, setSourceUtm] = useState('meta-ads');
  const [consent, setConsent] = useState(false);

  const [survivorId, setSurvivorId] = useState<number>(data.contacts[0]?.id ?? 1);
  const [loserId, setLoserId] = useState<number>(data.contacts[1]?.id ?? 2);
  const [importMode, setImportMode] = useState<'csv' | 'ghl'>('csv');
  const [importText, setImportText] = useState(
    'name,email,phone,venue\nClara Lindner,clara@example.de,+4915111223344,Seeblick Pavillon\nTobias Brandt,tobias@example.de,+4917299887766,Kaminhaus Bistro'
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
      onNotify(`Merged contact #${loserId} into #${survivorId} (DND & tags union preserved by Lean 4)`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const handleImport = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      if (importMode === 'csv') {
        const res = await postJson<{ imported?: number }>('/api/v2/contacts/import-csv', { csv_text: importText });
        onNotify(`Imported ${res.imported ?? 0} contacts from CSV`);
      } else {
        const parsed = JSON.parse(importText) as Record<string, unknown>;
        const res = await postJson<{ report?: { contacts_imported: number; opportunities_imported: number } }>(
          '/api/v2/contacts/import-ghl',
          parsed
        );
        onNotify(
          `Imported GHL v2 bundle: ${res.report?.contacts_imported ?? 0} contacts, ${res.report?.opportunities_imported ?? 0} deals`
        );
      }
      onCloseImport();
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  return (
    <>
      {showNew && (
        <div className="modal-backdrop" role="dialog" aria-modal="true">
          <button type="button" className="modal-scrim" aria-label="Close dialog" onClick={onCloseNew} tabIndex={-1} />
          <div className="modal-card">
            <div className="card-head">
              <h3 className="card-title">New Guest / Client Contact</h3>
              <button className="btn btn-sm" onClick={onCloseNew}>Close</button>
            </div>
            <form onSubmit={handleCreate} className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div>
                <label className="field-label">Full name</label>
                <input className="input" required value={name} onChange={(e) => setName(e.target.value)} />
              </div>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 12 }}>
                <div>
                  <label className="field-label">Email</label>
                  <input className="input" type="email" value={email} onChange={(e) => setEmail(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">Phone (E.164)</label>
                  <input className="input" aria-label="+49151" placeholder="+49151..." value={phone} onChange={(e) => setPhone(e.target.value)} />
                </div>
              </div>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr 1fr', gap: 12 }}>
                <div>
                  <label className="field-label">Venue</label>
                  <select className="select" value={venue} onChange={(e) => setVenue(e.target.value)}>
                    {venueOptions.map((vn) => (
                      <option key={vn} value={vn}>{vn}</option>
                    ))}
                  </select>
                </div>
                <div>
                  <label className="field-label">Segment</label>
                  <select className="select" value={seg} onChange={(e) => setSeg(e.target.value)}>
                    <option value="Hochzeit">Hochzeit</option>
                    <option value="Firmenfeier">Firmenfeier</option>
                    <option value="Stammgast">Stammgast</option>
                    <option value="Lieferant">Lieferant</option>
                  </select>
                </div>
                <div>
                  <label className="field-label">UTM Source</label>
                  <input className="input" value={sourceUtm} onChange={(e) => setSourceUtm(e.target.value)} />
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
        <div className="modal-backdrop" role="dialog" aria-modal="true">
          <button type="button" className="modal-scrim" aria-label="Close dialog" onClick={onCloseMerge} tabIndex={-1} />
          <div className="modal-card">
            <div className="card-head">
              <h3 className="card-title">Merge Duplicate Contacts (Lean 4 Monotonic DND)</h3>
              <button className="btn btn-sm" onClick={onCloseMerge}>Close</button>
            </div>
            <form onSubmit={handleMerge} className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>
                Tags, opportunities, and strictest DND flags are monotonically preserved (`CrmWorkflow.lean`).
              </div>
              <div>
                <label className="field-label">Survivor (Keep)</label>
                <select className="select" value={survivorId} onChange={(e) => setSurvivorId(Number(e.target.value))}>
                  {data.contacts.map((c) => (
                    <option key={c.id} value={c.id}>#{c.id} · {c.name} ({c.email_lower || c.phone_e164})</option>
                  ))}
                </select>
              </div>
              <div>
                <label className="field-label">Duplicate to Merge &amp; Absorb</label>
                <select className="select" value={loserId} onChange={(e) => setLoserId(Number(e.target.value))}>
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
        <div className="modal-backdrop" role="dialog" aria-modal="true">
          <button type="button" className="modal-scrim" aria-label="Close dialog" onClick={onCloseImport} tabIndex={-1} />
          <div className="modal-card" style={{ maxWidth: 620 }}>
            <div className="card-head">
              <h3 className="card-title">Import Contacts from GoHighLevel v2 JSON or CSV</h3>
              <button className="btn btn-sm" onClick={onCloseImport}>Close</button>
            </div>
            <form onSubmit={handleImport} className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div className="seg-toggle" style={{ width: 'fit-content' }}>
                <button type="button" className={`seg-btn ${importMode === 'csv' ? 'active' : ''}`} onClick={() => setImportMode('csv')}>
                  CSV (name,email,phone,venue)
                </button>
                <button
                  type="button"
                  className={`seg-btn ${importMode === 'ghl' ? 'active' : ''}`}
                  onClick={() => {
                    setImportMode('ghl');
                    setImportText(
                      JSON.stringify(
                        {
                          contacts: [
                            { id: 'ghl_101', firstName: 'Hannah', lastName: 'Koenig', email: 'hannah@example.de', phone: '+4917611223344', dnd: false, tags: ['VIP', 'GHL-Migration'] },
                          ],
                          opportunities: [
                            { id: 'opp_101', contactId: 'ghl_101', name: 'Firmenjubilaeum Koenig (90p)', monetaryValue: 7200, status: 'open', stageName: 'Angebot' },
                          ],
                        },
                        null,
                        2
                      )
                    );
                  }}
                >
                  GoHighLevel v2 Export JSON
                </button>
              </div>
              <textarea
                className="textarea mono"
                style={{ minHeight: 180 }}
                value={importText}
                onChange={(e) => setImportText(e.target.value)}
                required
              />
              <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
                <button type="button" className="btn" onClick={onCloseImport}>Cancel</button>
                <button type="submit" className="btn btn-primary">Import Now</button>
              </div>
            </form>
          </div>
        </div>
      )}
    </>
  );
}
