import { useState } from 'react';
import { ExternalLink, Plus, Send, Trash2 } from 'lucide-react';
import type { BootstrapPayload } from '../../types';
import { humanizeEnum, postJson } from '../../api';

interface Props {
  mode: 'campaigns' | 'forms';
  data: BootstrapPayload;
  hasReservations?: boolean;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function CampaignsFormsTab({ mode, data, hasReservations, onRefresh, onNotify }: Props) {
  const isHospitality = Boolean(
    data.modules?.allowed_routes?.includes('banquet') || data.modules?.allowed_routes?.includes('pos')
  );
  const reservationsEnabled = hasReservations ?? Boolean(data.modules?.enabled_ids?.includes('reservations-host'));
  const [campName, setCampName] = useState('');
  const [campChannel, setCampChannel] = useState('email');
  const [campSegment, setCampSegment] = useState('all');
  const [campSubject, setCampSubject] = useState(
    isHospitality ? 'Frühjahr-Menü & freie Veranstaltungstermine' : 'Seasonal Updates & Upcoming Dates'
  );
  const [campBody, setCampBody] = useState(
    isHospitality
      ? 'Liebe Gäste, entdecken Sie unsere neuen Event- und Bankett-Pakete...'
      : 'Hello, here are our latest program updates and upcoming dates...'
  );

  const [formSlug, setFormSlug] = useState(isHospitality ? 'corporate-catering' : 'general-enquiry');
  const [formTitle, setFormTitle] = useState(isHospitality ? 'Firmen-Catering & Tagungsanfrage' : 'General Contact & Enquiry');
  const [formDesc, setFormDesc] = useState(
    isHospitality
      ? 'Individuelle Anfrage für Tagungen, Workshops und Firmenfeiern.'
      : 'Send us your request and our team will follow up promptly.'
  );
  const [formFields, setFormFields] = useState<string[]>(
    isHospitality
      ? ['Firma / Organisation', 'Teilnehmerzahl', 'Wunschdatum', 'Technik & Verpflegung']
      : ['Organization / Name', 'Topic', 'Preferred Date', 'Details']
  );
  const [newFieldLabel, setNewFieldLabel] = useState('');

  const handleSendCampaign = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      const res = await postJson<{ campaign?: { sent_count: number; blocked_dnd_count: number } }>('/api/v2/campaigns', {
        name: campName.trim(),
        channel: campChannel,
        segment: campSegment,
        subject: campSubject.trim(),
        body: campBody.trim(),
      });
      setCampName('');
      onNotify(
        `Campaign queued: ${res.campaign?.sent_count ?? 0} allowed, ${res.campaign?.blocked_dnd_count ?? 0} skipped (DND/consent)`
      );
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const handleSaveForm = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      const cleanSlug = formSlug.trim().toLowerCase().replace(/[^a-z0-9-]/g, '-');
      await postJson('/api/v2/forms', {
        slug: cleanSlug,
        title: formTitle.trim(),
        description: formDesc.trim(),
        fields_json: JSON.stringify(formFields.map((label) => ({ label, type: 'text', required: true }))),
      });
      onNotify(`Hosted form live at /forms/${cleanSlug}`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  if (mode === 'campaigns') {
    return (
      <div className="kpi-grid">
        <div className="card card-pad col-5">
          <h3 className="card-title" style={{ marginBottom: 4 }}>New Email / WhatsApp Broadcast</h3>
          <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginBottom: 12 }}>
            Every recipient is checked against DSGVO consent and Do-Not-Disturb status automatically. Delivery mode: <strong>{humanizeEnum(data.transports?.mode ?? 'safe_outbox')}</strong>.
          </div>
          <form onSubmit={handleSendCampaign} style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
            <input className="input" required aria-label="Campaign name" placeholder="Campaign name (e.g. Frühjahr-Newsletter)" value={campName} onChange={(e) => setCampName(e.target.value)} />
            <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8 }}>
              <select className="select" aria-label="Broadcast channel" value={campChannel} onChange={(e) => setCampChannel(e.target.value)}>
                <option value="email">Email Newsletter</option>
                <option value="whatsapp">WhatsApp Broadcast</option>
              </select>
              <select className="select" aria-label="Target audience segment" value={campSegment} onChange={(e) => setCampSegment(e.target.value)}>
                <option value="all">All Eligible Contacts</option>
                {isHospitality ? (
                  <>
                    <option value="Hochzeit">Hochzeit Segment</option>
                    <option value="Firmenfeier">Firmenfeier Segment</option>
                  </>
                ) : (
                  <>
                    <option value="Partners">Partners &amp; Sponsors</option>
                    <option value="Members">Members &amp; Subscribers</option>
                  </>
                )}
              </select>
            </div>
            <input className="input" required aria-label="Subject" placeholder="Subject" value={campSubject} onChange={(e) => setCampSubject(e.target.value)} />
            <textarea className="textarea" aria-label="Broadcast message body" rows={4} required value={campBody} onChange={(e) => setCampBody(e.target.value)} />
            <button type="submit" className="btn btn-primary">
              <Send size={14} /> Run DSGVO Gate &amp; Queue Broadcast
            </button>
          </form>
        </div>

        <div className="card col-7">
          <div className="card-head">
            <h3 className="card-title">Sent / Queued Campaigns ({(data.campaigns ?? []).length})</h3>
          </div>
          <div className="table-wrap">
            <table className="data-table">
              <thead>
                <tr>
                  <th>Campaign</th>
                  <th>Channel</th>
                  <th>Allowed (Queued)</th>
                  <th>DND Blocked</th>
                  <th>Status</th>
                </tr>
              </thead>
              <tbody>
                {(data.campaigns ?? []).map((c) => (
                  <tr key={c.id}>
                    <td>
                      <div style={{ fontWeight: 700 }}>{c.name}</div>
                      <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>{c.subject}</div>
                    </td>
                    <td><span className="badge badge-info">{humanizeEnum(c.channel)}</span></td>
                    <td className="num" style={{ fontWeight: 700, color: 'var(--ok)' }}>{c.sent_count}</td>
                    <td className="num" style={{ fontWeight: 700, color: c.blocked_dnd_count > 0 ? 'var(--danger)' : 'var(--ink-muted)' }}>
                      {c.blocked_dnd_count}
                    </td>
                    <td><span className="badge badge-ok">{humanizeEnum(c.status)}</span></td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      </div>
    );
  }

  return (
    <div className="kpi-grid">
      <div className="card card-pad col-5">
        <h3 className="card-title" style={{ marginBottom: 10 }}>Build Custom Hosted Form (/forms/:slug)</h3>
        <form onSubmit={handleSaveForm} style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          <div style={{ display: 'grid', gridTemplateColumns: '1fr 1.5fr', gap: 8 }}>
            <div>
              <label htmlFor="cf-slug" className="field-label">URL Slug</label>
              <input id="cf-slug" className="input mono" required value={formSlug} onChange={(e) => setFormSlug(e.target.value)} />
            </div>
            <div>
              <label htmlFor="cf-title" className="field-label">Form Title</label>
              <input id="cf-title" className="input" required value={formTitle} onChange={(e) => setFormTitle(e.target.value)} />
            </div>
          </div>
          <input className="input" value={formDesc} onChange={(e) => setFormDesc(e.target.value)} aria-label="Subtitle / description" placeholder="Subtitle / description" />
          <div>
            <label className="field-label">Custom Fields ({formFields.length})</label>
            <div style={{ display: 'flex', flexDirection: 'column', gap: 6, marginBottom: 8 }}>
              {formFields.map((f, idx) => (
                <div key={idx} style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', padding: '6px 10px', border: '1px solid var(--border)', borderRadius: 'var(--radius-sm)', fontSize: 12.5 }}>
                  <span>{f}</span>
                  <button type="button" className="btn btn-sm" aria-label={`Remove field ${f}`} onClick={() => setFormFields(formFields.filter((_, i) => i !== idx))}>
                    <Trash2 size={11} />
                  </button>
                </div>
              ))}
            </div>
            <div style={{ display: 'flex', gap: 6 }}>
              <input className="input" aria-label="Add field label" placeholder="Add field label..." value={newFieldLabel} onChange={(e) => setNewFieldLabel(e.target.value)} />
              <button
                type="button"
                className="btn btn-sm"
                onClick={() => {
                  if (newFieldLabel.trim()) {
                    setFormFields([...formFields, newFieldLabel.trim()]);
                    setNewFieldLabel('');
                  }
                }}
              >
                <Plus size={12} /> Add
              </button>
            </div>
          </div>
          <button type="submit" className="btn btn-primary btn-sm">Publish Hosted Form</button>
        </form>
      </div>

      <div className="card col-7">
        <div className="card-head">
          <h3 className="card-title">
            {reservationsEnabled ? 'Live Public Forms & Self-Service Booking' : 'Live Public Hosted Forms'}
          </h3>
          {reservationsEnabled && (
            <a className="btn btn-sm btn-primary" href="/book" target="_blank" rel="noreferrer">
              <ExternalLink size={12} /> Open /book Slot Picker
            </a>
          )}
        </div>
        <div className="table-wrap">
          <table className="data-table">
            <thead>
              <tr>
                <th>Hosted Route</th>
                <th>Title</th>
                <th>Submissions</th>
                <th>Open</th>
              </tr>
            </thead>
            <tbody>
              {(data.custom_forms ?? []).map((f) => (
                <tr key={f.id}>
                  <td className="mono" style={{ fontWeight: 700 }}>/forms/{f.slug}</td>
                  <td>
                    <div style={{ fontWeight: 600 }}>{f.title}</div>
                    <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>{f.description}</div>
                  </td>
                  <td className="num"><span className="badge badge-ok">{f.submissions_count}</span></td>
                  <td>
                    <a className="btn btn-sm" href={`/forms/${f.slug}`} target="_blank" rel="noreferrer">
                      <ExternalLink size={12} /> Open Live
                    </a>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>
    </div>
  );
}
