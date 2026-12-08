import { useMemo, useState } from 'react';
import { Ban, CheckCircle2, Plus, Search, Star } from 'lucide-react';
import type { BootstrapPayload, Contact } from '../types';
import { postJson } from '../api';
import { ChatterDrawer } from '../components/ChatterDrawer';

interface Props {
  data: BootstrapPayload;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

type SmartList = 'all' | 'hot' | 'wedding' | 'corporate' | 'consent' | 'dnd';

export function ContactsView({ data, onRefresh, onNotify }: Props) {
  const [segment, setSegment] = useState<SmartList>('all');
  const [search, setSearch] = useState('');
  const [selected, setSelected] = useState<Contact | null>(null);
  const [showNew, setShowNew] = useState(false);

  const [name, setName] = useState('');
  const [email, setEmail] = useState('');
  const [phone, setPhone] = useState('');
  const [venue, setVenue] = useState('Tegeler Seeterrassen');
  const [seg, setSeg] = useState('Hochzeit');
  const [sourceUtm, setSourceUtm] = useState('meta-ads');
  const [consent, setConsent] = useState(true);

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
        c.preferred_venue.toLowerCase().includes(s)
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

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      {/* GHL Dynamic Smart Lists Bar */}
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
        <div style={{ display: 'flex', gap: 8 }}>
          <div style={{ position: 'relative' }}>
            <Search size={14} style={{ position: 'absolute', left: 10, top: 11, color: 'var(--ink-muted)' }} />
            <input
              className="input"
              style={{ paddingLeft: 32, width: 230 }}
              placeholder="Search contacts..."
              value={search}
              onChange={(e) => setSearch(e.target.value)}
            />
          </div>
          <button className="btn btn-primary" onClick={() => setShowNew(true)}>
            <Plus size={15} /> Add Contact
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
                <th>Source / UTM</th>
                <th>DSGVO / DND</th>
              </tr>
            </thead>
            <tbody>
              {filtered.map((c) => (
                <tr key={c.id} style={{ cursor: 'pointer' }} onClick={() => setSelected(c)}>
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
                  <td style={{ width: 140 }}>
                    <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                      <div className="meter-track" style={{ flex: 1 }}>
                        <div className={`meter-fill ${c.lead_score >= 75 ? 'ok' : ''}`} style={{ width: `${c.lead_score}%` }} />
                      </div>
                      <strong className="num" style={{ fontSize: 12 }}>{c.lead_score}</strong>
                    </div>
                  </td>
                  <td><span className="badge badge-neutral">{c.source_utm || 'Direct'}</span></td>
                  <td>
                    {c.global_dnd ? (
                      <span className="badge badge-danger"><Ban size={11} /> DND Locked</span>
                    ) : (
                      <span className="badge badge-ok"><CheckCircle2 size={11} /> Opt-In OK</span>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>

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
              <button
                className="btn btn-sm"
                onClick={async () => {
                  await postJson(`/api/v2/contacts/${selected.id}/meta`, { global_dnd: !selected.global_dnd });
                  onNotify(selected.global_dnd ? 'DND unlocked' : 'DND locked');
                  setSelected({ ...selected, global_dnd: !selected.global_dnd });
                  await onRefresh();
                }}
              >
                {selected.global_dnd ? 'Unlock Global DND' : 'Enable Global DND'}
              </button>
              <button
                className="btn btn-sm"
                onClick={async () => {
                  const res = await postJson<{ ok: boolean; result?: { reason: string } }>('/api/v2/reviews/request', {
                    contact_id: selected.id,
                    channel: 'whatsapp',
                    source_doc: `contact-${selected.id}-${Date.now()}`,
                  });
                  onNotify(res.ok ? 'Review request sent!' : `Blocked: ${res.result?.reason ?? 'denied'}`, !res.ok);
                }}
              >
                <Star size={13} /> Request Google Review
              </button>
            </div>
            {selected.notes && (
              <div style={{ padding: 10, background: 'var(--surface-2)', borderRadius: 'var(--radius-sm)', fontSize: 13 }}>
                {selected.notes}
              </div>
            )}
          </div>
        )}
      </ChatterDrawer>
    </div>
  );
}
