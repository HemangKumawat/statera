import { useEffect, useMemo, useState } from 'react';
import {
  Award,
  Ban,
  CheckCircle2,
  Download,
  FileSpreadsheet,
  GitMerge,
  Pencil,
  Plus,
  Save,
  Search,
  Star,
  Upload,
} from 'lucide-react';
import type { BootstrapPayload, Contact } from '../types';
import { downloadWithRole, humanizeEnum, postJson } from '../api';
import { ChatterDrawer } from '../components/ChatterDrawer';
import { ContactModals } from './contacts/ContactModals';
import { ContactDrawerExtras } from './contacts/ContactDrawerExtras';

interface Props {
  data: BootstrapPayload;
  focusId?: number | null;
  onClearFocus?: () => void;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

type SmartList = 'all' | 'hot' | 'wedding' | 'corporate' | 'consent' | 'dnd';

export function ContactsView({ data, focusId, onClearFocus, onRefresh, onNotify }: Props) {
  const enabledIds = data.modules?.enabled_ids;
  const posEnabled = Boolean(enabledIds?.includes('hospitality-pos'));
  const banquetEnabled = Boolean(enabledIds?.includes('banquet-events'));
  const isHospitality = posEnabled || banquetEnabled;
  const reviewsEnabled = Boolean(enabledIds?.includes('growth-automation') || enabledIds?.includes('reputation-reach'));
  const [segment, setSegment] = useState<SmartList>('all');
  const [search, setSearch] = useState('');
  const [selected, setSelected] = useState<Contact | null>(null);
  const [editing, setEditing] = useState(false);
  const [showNew, setShowNew] = useState(false);
  const [showMerge, setShowMerge] = useState(false);
  const [showImport, setShowImport] = useState(false);

  const [edName, setEdName] = useState('');
  const [edEmail, setEdEmail] = useState('');
  const [edPhone, setEdPhone] = useState('');
  const [edVenue, setEdVenue] = useState('');
  const [edSeg, setEdSeg] = useState('');
  const [edScore, setEdScore] = useState('70');
  const [edTags, setEdTags] = useState('');
  const [edNotes, setEdNotes] = useState('');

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

  useEffect(() => {
    if (focusId) {
      const found = data.contacts.find((c) => c.id === focusId);
      if (found) openContact(found);
      onClearFocus?.();
    }
  }, [focusId, data.contacts, onClearFocus]);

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

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 10 }}>
        <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
          {[
            { id: 'all', label: `All (${data.contacts.length})` },
            { id: 'hot', label: 'Priority (≥70)' },
            ...(banquetEnabled ? [{ id: 'wedding', label: 'Weddings' }] : []),
            { id: 'corporate', label: isHospitality ? 'Corporate' : 'Organizations' },
            { id: 'consent', label: 'Not DND (Transactional)' },
            { id: 'dnd', label: 'DND Locked' },
          ].map((s) => (
            <button
              key={s.id}
              type="button"
              aria-pressed={segment === s.id}
              className={`btn btn-sm ${segment === s.id ? 'btn-primary' : ''}`}
              onClick={() => setSegment(s.id as SmartList)}
            >
              {s.label}
            </button>
          ))}
        </div>
        <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
          <div style={{ position: 'relative' }}>
            <Search size={14} style={{ position: 'absolute', insetInlineStart: 10, top: 11, color: 'var(--ink-muted)' }} />
            <input
              className="input"
              style={{ paddingInlineStart: 32, width: 200 }}
              aria-label="Search contacts & tags" placeholder="Search contacts & tags..."
              value={search}
              onChange={(e) => setSearch(e.target.value)}
            />
          </div>
          <button type="button" className="btn btn-sm" onClick={() => setShowMerge(true)}>
            <GitMerge size={13} /> Merge
          </button>
          <button type="button" className="btn btn-sm" onClick={() => setShowImport(true)}>
            <Upload size={13} /> Import Excel / CSV
          </button>
          <button
            type="button"
            className="btn btn-sm"
            onClick={() =>
              void downloadWithRole('/api/v3/export/contacts.xlsx', 'statera-contacts.xlsx').catch((err) =>
                onNotify(String(err), true)
              )
            }
          >
            <FileSpreadsheet size={13} /> Excel (.xlsx)
          </button>
          <button type="button"
            className="btn btn-sm"
            onClick={() =>
              void downloadWithRole('/api/v2/contacts/export.csv', 'statera-contacts.csv').catch((err) =>
                onNotify(String(err), true)
              )
            }
          >
            <Download size={13} /> Export CSV
          </button>
          <button type="button" className="btn btn-primary btn-sm" onClick={() => setShowNew(true)}>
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
                <th>{isHospitality ? 'Venue' : 'Location'}</th>
                <th>{isHospitality ? 'Lead Score' : 'Score'}</th>
                <th>{posEnabled ? 'Loyalty / Tags' : 'Tags'}</th>
                <th>DSGVO / DND</th>
              </tr>
            </thead>
            <tbody>
              {filtered.map((c) => {
                const loy = loyaltyByContact(c.id);
                return (
                  <tr
                    key={c.id}
                    style={{ cursor: 'pointer' }}
                    onClick={() => openContact(c)}
                  >
                    <td>
                      <button
                        type="button"
                        className="row-link-btn"
                        onClick={(e) => { e.stopPropagation(); openContact(c); }}
                      >
                        {c.name}
                      </button>
                      <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                        {c.segment}{c.company_name ? ` · ${c.company_name}` : ''}
                        {c.leitweg_id && <span className="badge badge-info mono" style={{ marginInlineStart: 6, fontSize: 10 }}>BT-10: {c.leitweg_id}</span>}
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
                        <span className="badge badge-neutral" title="Not on global Do-Not-Disturb; marketing broadcasts still require explicit DSGVO opt-in consent"><CheckCircle2 size={11} /> Not DND</span>
                      )}
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      </div>

      <ContactModals
        data={data}
        showNew={showNew}
        showMerge={showMerge}
        showImport={showImport}
        onCloseNew={() => setShowNew(false)}
        onCloseMerge={() => setShowMerge(false)}
        onCloseImport={() => setShowImport(false)}
        onRefresh={onRefresh}
        onNotify={onNotify}
      />

      <ChatterDrawer
        open={selected !== null}
        onClose={() => setSelected(null)}
        title={selected?.name ?? ''}
        subtitle={selected ? `${selected.segment}, ${selected.preferred_venue}, Score ${selected.lead_score}` : ''}
        recordType="contact"
        recordId={selected?.id ?? 0}
        onNotify={onNotify}
      >
        {selected && (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
            <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
              <button type="button" className="btn btn-sm" onClick={() => setEditing((v) => !v)}>
                <Pencil size={13} /> {editing ? 'Cancel Edit' : 'Edit Profile'}
              </button>
              <button type="button"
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
              {posEnabled && (
                <button type="button"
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
              )}
              {reviewsEnabled && (
                <button type="button"
                  className="btn btn-sm"
                  onClick={async () => {
                    try {
                      const res = await postJson<{ ok: boolean; error?: string; result?: { reason: string } }>('/api/v2/reviews/request', {
                        contact_id: selected.id,
                        channel: 'whatsapp',
                        source_doc: `contact-${selected.id}-${Date.now()}`,
                      });
                      const reason = res.result?.reason ?? '';
                      if (res.ok && reason === 'recorded_no_destination') {
                        onNotify('Review request recorded (no phone/email on contact — nothing sent)');
                      } else if (res.ok && reason === 'queued_safe_draft') {
                        onNotify('Review request saved as safe draft (transport is not live)');
                      } else if (res.ok) {
                        onNotify('Review request queued for live transport dispatch');
                      } else {
                        onNotify(res.error || `Blocked: ${humanizeEnum(reason || 'denied')}`, true);
                      }
                    } catch (err) {
                      onNotify(String(err), true);
                    }
                  }}
                >
                  <Star size={13} /> Request Review
                </button>
              )}
            </div>

            {editing ? (
              <form onSubmit={handleSaveEdit} style={{ display: 'flex', flexDirection: 'column', gap: 10, padding: 12, background: 'var(--surface-2)', borderRadius: 'var(--radius-sm)' }}>
                <div>
                  <label htmlFor="ed-contact-name" className="field-label">Name</label>
                  <input id="ed-contact-name" className="input" required value={edName} onChange={(e) => setEdName(e.target.value)} />
                </div>
                <div className="form-grid-2">
                  <div>
                    <label htmlFor="ed-contact-email" className="field-label">Email</label>
                    <input id="ed-contact-email" className="input" value={edEmail} onChange={(e) => setEdEmail(e.target.value)} />
                  </div>
                  <div>
                    <label htmlFor="ed-contact-phone" className="field-label">Phone</label>
                    <input id="ed-contact-phone" className="input" value={edPhone} onChange={(e) => setEdPhone(e.target.value)} />
                  </div>
                </div>
                <div className="form-grid-3">
                  <div>
                    <label htmlFor="ed-contact-venue" className="field-label">{isHospitality ? 'Venue' : 'Location'}</label>
                    <input id="ed-contact-venue" className="input" value={edVenue} onChange={(e) => setEdVenue(e.target.value)} />
                  </div>
                  <div>
                    <label htmlFor="ed-contact-seg" className="field-label">Segment</label>
                    <input id="ed-contact-seg" className="input" value={edSeg} onChange={(e) => setEdSeg(e.target.value)} />
                  </div>
                  <div>
                    <label htmlFor="ed-contact-score" className="field-label">Score</label>
                    <input id="ed-contact-score" className="input num" type="number" min={0} max={100} value={edScore} onChange={(e) => setEdScore(e.target.value)} />
                  </div>
                </div>
                <div>
                  <label htmlFor="ed-contact-tags" className="field-label">Tags (comma-separated)</label>
                  <input id="ed-contact-tags" className="input" value={edTags} onChange={(e) => setEdTags(e.target.value)} />
                </div>
                <div>
                  <label htmlFor="ed-contact-notes" className="field-label">Notes</label>
                  <textarea id="ed-contact-notes" className="textarea" rows={2} value={edNotes} onChange={(e) => setEdNotes(e.target.value)} />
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
            <ContactDrawerExtras
              contact={selected}
              fallbackDocs={data.documents ?? []}
              onUpdatedContact={setSelected}
              onRefresh={onRefresh}
              onNotify={onNotify}
            />
          </div>
        )}
      </ChatterDrawer>
    </div>
  );
}
