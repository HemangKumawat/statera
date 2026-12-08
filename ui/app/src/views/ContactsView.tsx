import { useEffect, useMemo, useState } from 'react';
import {
  Award,
  Ban,
  CheckCircle2,
  Download,
  GitMerge,
  Pencil,
  Plus,
  Save,
  Search,
  Star,
  Upload,
} from 'lucide-react';
import type { BootstrapPayload, Contact } from '../types';
import { downloadWithRole, postJson } from '../api';
import { ChatterDrawer } from '../components/ChatterDrawer';

interface Props {
  data: BootstrapPayload;
  focusId?: number | null;
  onClearFocus?: () => void;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

type SmartList = 'all' | 'hot' | 'wedding' | 'corporate' | 'consent' | 'dnd';

export function ContactsView({ data, focusId, onClearFocus, onRefresh, onNotify }: Props) {
  const [segment, setSegment] = useState<SmartList>('all');
  const [search, setSearch] = useState('');
  const [selected, setSelected] = useState<Contact | null>(null);
  const [editing, setEditing] = useState(false);
  const [showNew, setShowNew] = useState(false);
  const [showMerge, setShowMerge] = useState(false);
  const [showImport, setShowImport] = useState(false);

  const [name, setName] = useState('');
  const [email, setEmail] = useState('');
  const [phone, setPhone] = useState('');
  const [venue, setVenue] = useState('Tegeler Seeterrassen');
  const [seg, setSeg] = useState('Hochzeit');
  const [sourceUtm, setSourceUtm] = useState('meta-ads');
  const [consent, setConsent] = useState(true);

  const [edName, setEdName] = useState('');
  const [edEmail, setEdEmail] = useState('');
  const [edPhone, setEdPhone] = useState('');
  const [edVenue, setEdVenue] = useState('');
  const [edSeg, setEdSeg] = useState('');
  const [edScore, setEdScore] = useState('70');
  const [edTags, setEdTags] = useState('');
  const [edNotes, setEdNotes] = useState('');

  const [survivorId, setSurvivorId] = useState<number>(data.contacts[0]?.id ?? 1);
  const [loserId, setLoserId] = useState<number>(data.contacts[1]?.id ?? 2);
  const [importMode, setImportMode] = useState<'csv' | 'ghl'>('csv');
  const [importText, setImportText] = useState(
    'name,email,phone,venue\nClara Lindner,clara@example.de,+4915111223344,Tegeler Seeterrassen\nTobias Brandt,tobias@example.de,+4917299887766,Restaurant Neumanns'
  );

  useEffect(() => {
    if (focusId) {
      const found = data.contacts.find((c) => c.id === focusId);
      if (found) openContact(found);
      onClearFocus?.();
    }
  }, [focusId, data.contacts, onClearFocus]);

  const openContact = (c: Contact) => {
    setSelected(c);
    setEdName(c.name);
    setEdEmail(c.email_lower);
    setEdPhone(c.phone_e164);
    setEdVenue(c.preferred_venue);
    setEdSeg(c.segment);
    setEdScore(String(c.lead_score));
    setEdTags(c.tags.join(', '));
    setEdNotes(c.notes);
    setEditing(false);
  };

  const loyaltyByContact = (cid: number) => data.loyalty_accounts?.find((l) => l.contact_id === cid);

  const filtered = useMemo(() => {
    const s = search.trim().toLowerCase();
    return data.contacts.filter((c) => {
      if (segment === 'hot' && c.lead_score < 70) return false;
      if (segment === 'wedding' && !c.segment.toLowerCase().includes('hochzeit') && !c.segment.toLowerCase().includes('wedding')) return false;
      if (segment === 'corporate' && !c.segment.toLowerCase().includes('firmen') && !c.segment.toLowerCase().includes('corp')) return false;
      if (segment === 'consent' && c.global_dnd) return false;
      if (segment === 'dnd' && !c.global_dnd) return false;
      if (!s) return true;
      return (
        c.name.toLowerCase().includes(s) ||
        c.email_lower.toLowerCase().includes(s) ||
        c.phone_e164.toLowerCase().includes(s) ||
        c.preferred_venue.toLowerCase().includes(s) ||
        c.tags.some((t) => t.toLowerCase().includes(s))
      );
    });
  }, [data.contacts, segment, search]);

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
      setShowNew(false);
      onNotify(`Contact '${name.trim()}' saved`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const handleSaveEdit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!selected) return;
    try {
      const tags = edTags
        .split(',')
        .map((t) => t.trim())
        .filter(Boolean);
      await postJson(`/api/v2/contacts/${selected.id}/edit`, {
        name: edName.trim(),
        email: edEmail.trim(),
        phone: edPhone.trim(),
        source_utm: selected.source_utm,
        preferred_venue: edVenue,
        segment: edSeg,
        lead_score: Number.parseInt(edScore, 10) || 60,
        tags,
        notes: edNotes,
      });
      onNotify(`Updated contact '${edName.trim()}'`);
      setSelected({
        ...selected,
        name: edName.trim(),
        email_lower: edEmail.trim(),
        phone_e164: edPhone.trim(),
        preferred_venue: edVenue,
        segment: edSeg,
        lead_score: Number.parseInt(edScore, 10) || 60,
        tags,
        notes: edNotes,
      });
      setEditing(false);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const handleMerge = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      await postJson('/api/v2/contacts/merge', { survivor_id: survivorId, loser_id: loserId });
      setShowMerge(false);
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
      setShowImport(false);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 10 }}>
        <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
          {[
            { id: 'all', label: `All (${data.contacts.length})` },
            { id: 'hot', label: 'Hot Leads (≥70)' },
            { id: 'wedding', label: 'Weddings' },
            { id: 'corporate', label: 'Corporate' },
            { id: 'consent', label: 'DSGVO Opt-In' },
            { id: 'dnd', label: 'DND Locked' },
          ].map((s) => (
            <button
              key={s.id}
              className={`btn btn-sm ${segment === s.id ? 'btn-primary' : ''}`}
              onClick={() => setSegment(s.id as SmartList)}
            >
              {s.label}
            </button>
          ))}
        </div>
        <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
          <div style={{ position: 'relative' }}>
            <Search size={14} style={{ position: 'absolute', left: 10, top: 11, color: 'var(--ink-muted)' }} />
            <input
              className="input"
              style={{ paddingLeft: 32, width: 200 }}
              placeholder="Search contacts & tags..."
              value={search}
              onChange={(e) => setSearch(e.target.value)}
            />
          </div>
          <button className="btn btn-sm" onClick={() => setShowMerge(true)}>
            <GitMerge size={13} /> Merge
          </button>
          <button className="btn btn-sm" onClick={() => setShowImport(true)}>
            <Upload size={13} /> Import GHL / CSV
          </button>
          <button
            className="btn btn-sm"
            onClick={() =>
              void downloadWithRole('/api/v2/contacts/export.csv', 'statera-contacts.csv').catch((err) =>
                onNotify(String(err), true)
              )
            }
          >
            <Download size={13} /> Export CSV
          </button>
          <button className="btn btn-primary btn-sm" onClick={() => setShowNew(true)}>
            <Plus size={14} /> Add Contact
          </button>
        </div>
      </div>

      <div className="card">
        <div className="table-wrap">
          <table className="data-table">
            <thead>
              <tr>
                <th>Name &amp; Segment</th>
                <th>Email / Phone</th>
                <th>Venue</th>
                <th>Lead Score</th>
                <th>Loyalty / Tags</th>
                <th>DSGVO / DND</th>
              </tr>
            </thead>
            <tbody>
              {filtered.map((c) => {
                const loy = loyaltyByContact(c.id);
                return (
                  <tr key={c.id} style={{ cursor: 'pointer' }} onClick={() => openContact(c)}>
                    <td>
                      <div style={{ fontWeight: 700 }}>{c.name}</div>
                      <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                        {c.segment}{c.company_name ? ` · ${c.company_name}` : ''}
                      </div>
                    </td>
                    <td>
                      <div style={{ fontSize: 13 }}>{c.email_lower || '—'}</div>
                      <div className="num" style={{ fontSize: 12, color: 'var(--ink-muted)' }}>{c.phone_e164 || '—'}</div>
                    </td>
                    <td>{c.preferred_venue}</td>
                    <td style={{ width: 130 }}>
                      <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                        <div className="meter-track" style={{ flex: 1 }}>
                          <div className={`meter-fill ${c.lead_score >= 75 ? 'ok' : ''}`} style={{ width: `${c.lead_score}%` }} />
                        </div>
                        <strong className="num" style={{ fontSize: 12 }}>{c.lead_score}</strong>
                      </div>
                    </td>
                    <td>
                      <div style={{ display: 'flex', gap: 4, flexWrap: 'wrap' }}>
                        {loy && (
                          <span className="badge badge-warn">
                            <Award size={10} /> {loy.stamps} stamps · {loy.points}pt
                          </span>
                        )}
                        {c.tags.slice(0, 2).map((t) => (
                          <span key={t} className="badge badge-neutral">{t}</span>
                        ))}
                      </div>
                    </td>
                    <td>
                      {c.global_dnd ? (
                        <span className="badge badge-danger"><Ban size={11} /> DND Locked</span>
                      ) : (
                        <span className="badge badge-ok"><CheckCircle2 size={11} /> Opt-In OK</span>
                      )}
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      </div>

      {/* Add Contact Modal */}
      {showNew && (
        <div className="modal-backdrop" onClick={() => setShowNew(false)}>
          <div className="modal-card" onClick={(e) => e.stopPropagation()}>
            <div className="card-head">
              <h3 className="card-title">New Guest / Client Contact</h3>
              <button className="btn btn-sm" onClick={() => setShowNew(false)}>Close</button>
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
                  <input className="input" placeholder="+49151..." value={phone} onChange={(e) => setPhone(e.target.value)} />
                </div>
              </div>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr 1fr', gap: 12 }}>
                <div>
                  <label className="field-label">Venue</label>
                  <select className="select" value={venue} onChange={(e) => setVenue(e.target.value)}>
                    <option value="Tegeler Seeterrassen">Tegeler Seeterrassen</option>
                    <option value="Restaurant Neumanns">Restaurant Neumanns</option>
                    <option value="Neffes">Neffes</option>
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
                <button type="button" className="btn" onClick={() => setShowNew(false)}>Cancel</button>
                <button type="submit" className="btn btn-primary">Save Contact</button>
              </div>
            </form>
          </div>
        </div>
      )}

      {/* Merge Duplicate Contacts Modal */}
      {showMerge && (
        <div className="modal-backdrop" onClick={() => setShowMerge(false)}>
          <div className="modal-card" onClick={(e) => e.stopPropagation()}>
            <div className="card-head">
              <h3 className="card-title">Merge Duplicate Contacts (Lean 4 Monotonic DND)</h3>
              <button className="btn btn-sm" onClick={() => setShowMerge(false)}>Close</button>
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
                <button type="button" className="btn" onClick={() => setShowMerge(false)}>Cancel</button>
                <button type="submit" className="btn btn-primary">Merge Contacts</button>
              </div>
            </form>
          </div>
        </div>
      )}

      {/* Import GHL v2 / CSV Modal */}
      {showImport && (
        <div className="modal-backdrop" onClick={() => setShowImport(false)}>
          <div className="modal-card" style={{ maxWidth: 620 }} onClick={(e) => e.stopPropagation()}>
            <div className="card-head">
              <h3 className="card-title">Import Contacts from GoHighLevel v2 JSON or CSV</h3>
              <button className="btn btn-sm" onClick={() => setShowImport(false)}>Close</button>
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
                <button type="button" className="btn" onClick={() => setShowImport(false)}>Cancel</button>
                <button type="submit" className="btn btn-primary">Import Now</button>
              </div>
            </form>
          </div>
        </div>
      )}

      <ChatterDrawer
        open={selected !== null}
        onClose={() => setSelected(null)}
        title={selected?.name ?? ''}
        subtitle={selected ? `${selected.segment} · ${selected.preferred_venue} · Score ${selected.lead_score}` : ''}
        recordType="contact"
        recordId={selected?.id ?? 0}
        onNotify={onNotify}
      >
        {selected && (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
            <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
              <button className="btn btn-sm" onClick={() => setEditing((v) => !v)}>
                <Pencil size={13} /> {editing ? 'Cancel Edit' : 'Edit Profile'}
              </button>
              <button
                className="btn btn-sm"
                onClick={async () => {
                  try {
                    await postJson(`/api/v2/contacts/${selected.id}/meta`, { global_dnd: !selected.global_dnd });
                    onNotify(selected.global_dnd ? 'DND unlocked' : 'DND locked');
                    setSelected({ ...selected, global_dnd: !selected.global_dnd });
                    await onRefresh();
                  } catch (err) {
                    onNotify(String(err), true);
                  }
                }}
              >
                {selected.global_dnd ? 'Unlock Global DND' : 'Enable Global DND'}
              </button>
              <button
                className="btn btn-sm"
                onClick={async () => {
                  try {
                    await postJson('/api/v2/loyalty/award', { contact_id: selected.id, stamps: 1, points: 50 });
                    onNotify(`+1 loyalty stamp & +50 pts awarded to ${selected.name}`);
                    await onRefresh();
                  } catch (err) {
                    onNotify(String(err), true);
                  }
                }}
              >
                <Award size={13} /> +1 Loyalty Stamp
              </button>
              <button
                className="btn btn-sm"
                onClick={async () => {
                  try {
                    const res = await postJson<{ ok: boolean; result?: { reason: string } }>('/api/v2/reviews/request', {
                      contact_id: selected.id,
                      channel: 'whatsapp',
                      source_doc: `contact-${selected.id}-${Date.now()}`,
                    });
                    onNotify(res.ok ? 'Review request sent!' : `Blocked: ${res.result?.reason ?? 'denied'}`, !res.ok);
                  } catch (err) {
                    onNotify(String(err), true);
                  }
                }}
              >
                <Star size={13} /> Request Review
              </button>
            </div>

            {editing ? (
              <form onSubmit={handleSaveEdit} style={{ display: 'flex', flexDirection: 'column', gap: 10, padding: 12, background: 'var(--surface-2)', borderRadius: 'var(--radius-sm)' }}>
                <div>
                  <label className="field-label">Name</label>
                  <input className="input" required value={edName} onChange={(e) => setEdName(e.target.value)} />
                </div>
                <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8 }}>
                  <div>
                    <label className="field-label">Email</label>
                    <input className="input" value={edEmail} onChange={(e) => setEdEmail(e.target.value)} />
                  </div>
                  <div>
                    <label className="field-label">Phone</label>
                    <input className="input" value={edPhone} onChange={(e) => setEdPhone(e.target.value)} />
                  </div>
                </div>
                <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr 80px', gap: 8 }}>
                  <div>
                    <label className="field-label">Venue</label>
                    <input className="input" value={edVenue} onChange={(e) => setEdVenue(e.target.value)} />
                  </div>
                  <div>
                    <label className="field-label">Segment</label>
                    <input className="input" value={edSeg} onChange={(e) => setEdSeg(e.target.value)} />
                  </div>
                  <div>
                    <label className="field-label">Score</label>
                    <input className="input num" type="number" min={0} max={100} value={edScore} onChange={(e) => setEdScore(e.target.value)} />
                  </div>
                </div>
                <div>
                  <label className="field-label">Tags (comma-separated)</label>
                  <input className="input" value={edTags} onChange={(e) => setEdTags(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">Notes</label>
                  <textarea className="textarea" rows={2} value={edNotes} onChange={(e) => setEdNotes(e.target.value)} />
                </div>
                <button type="submit" className="btn btn-primary btn-sm">
                  <Save size={13} /> Save Contact Profile
                </button>
              </form>
            ) : (
              selected.notes && (
                <div style={{ padding: 10, background: 'var(--surface-2)', borderRadius: 'var(--radius-sm)', fontSize: 13 }}>
                  {selected.notes}
                </div>
              )
            )}
          </div>
        )}
      </ChatterDrawer>
    </div>
  );
}
