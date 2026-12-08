import { useEffect, useState } from 'react';
import { CalendarDays, CheckCircle2, FileInput, Send } from 'lucide-react';
import type { CustomForm } from '../types';
import { postJson } from '../api';

interface Props {
  slug?: string;
}

export function PublicEnquiryView({ slug = 'banquet-enquiry' }: Props) {
  const [customForm, setCustomForm] = useState<CustomForm | null>(null);
  const [answers, setAnswers] = useState<Record<string, string>>({});

  const [name, setName] = useState('');
  const [email, setEmail] = useState('');
  const [phone, setPhone] = useState('');
  const [venue, setVenue] = useState('Tegeler Seeterrassen');
  const [room, setRoom] = useState('Palais + Galerie');
  const [eventType, setEventType] = useState('Hochzeit');
  const [guests, setGuests] = useState('100');
  const [date, setDate] = useState('2027-06-12');
  const [message, setMessage] = useState('');
  const [consent, setConsent] = useState(true);
  const [submitted, setSubmitted] = useState(false);
  const [error, setError] = useState('');

  const isCustomSlug = slug && slug !== 'banquet-enquiry';

  useEffect(() => {
    if (!isCustomSlug) return;
    void fetch(`/api/v2/public/forms/${encodeURIComponent(slug)}`)
      .then((r) => r.json())
      .then((d: { ok?: boolean; form?: CustomForm }) => {
        if (d.ok && d.form) setCustomForm(d.form);
      })
      .catch(() => setCustomForm(null));
  }, [slug, isCustomSlug]);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setError('');
    try {
      if (isCustomSlug && customForm) {
        await postJson(`/api/v2/public/forms/${encodeURIComponent(slug)}/submit`, {
          name: name.trim(),
          email: email.trim(),
          phone: phone.trim(),
          answers,
        });
      } else {
        await postJson('/api/v2/public/enquiry', {
          name,
          email,
          phone,
          venue_name: venue,
          room_name: room,
          event_type: eventType,
          guests: Number.parseInt(guests, 10) || 60,
          event_date: date,
          message,
          dsgvo_consent: consent,
        });
      }
      setSubmitted(true);
    } catch (err) {
      setError(String(err));
    }
  };

  if (isCustomSlug && customForm) {
    let fields: { label: string; type?: string; required?: boolean }[] = [];
    try {
      fields = JSON.parse(customForm.fields_json) as { label: string; type?: string; required?: boolean }[];
    } catch {
      fields = [];
    }
    return (
      <div style={{ maxWidth: 640, margin: '36px auto', padding: '0 16px 48px' }}>
        <div className="card">
          <div className="card-head" style={{ background: 'var(--surface-2)' }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
              <FileInput size={20} style={{ color: 'var(--brand)' }} />
              <div>
                <h1 style={{ margin: 0, fontSize: 18, fontWeight: 800 }}>{customForm.title}</h1>
                <div style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>{customForm.description}</div>
              </div>
            </div>
            <a className="btn btn-sm" href="/">Back to Statera</a>
          </div>
          <div className="card-pad">
            {submitted ? (
              <div style={{ textAlign: 'center', padding: 24 }}>
                <CheckCircle2 size={36} style={{ color: 'var(--ok)', marginBottom: 10 }} />
                <h2 style={{ margin: '0 0 8px' }}>Vielen Dank!</h2>
                <p style={{ color: 'var(--ink-muted)', marginBottom: 18 }}>
                  Ihre Eingaben wurden direkt an CRM, Inbox und aktive Workflows übergeben.
                </p>
                <a className="btn btn-primary" href="/">In Statera ansehen</a>
              </div>
            ) : (
              <form onSubmit={handleSubmit} style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
                {error && <div className="badge badge-danger">{error}</div>}
                <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
                  <div>
                    <label className="field-label">Name</label>
                    <input className="input" required value={name} onChange={(e) => setName(e.target.value)} />
                  </div>
                  <div>
                    <label className="field-label">E-Mail</label>
                    <input className="input" type="email" required value={email} onChange={(e) => setEmail(e.target.value)} />
                  </div>
                </div>
                {fields.map((f, idx) => (
                  <div key={idx}>
                    <label className="field-label">{f.label}</label>
                    <input
                      className="input"
                      required={f.required}
                      value={answers[f.label] ?? ''}
                      onChange={(e) => setAnswers({ ...answers, [f.label]: e.target.value })}
                    />
                  </div>
                ))}
                <button type="submit" className="btn btn-primary btn-lg">
                  <Send size={15} /> Formular absenden
                </button>
              </form>
            )}
          </div>
        </div>
      </div>
    );
  }

  return (
    <div style={{ maxWidth: 660, margin: '36px auto', padding: '0 16px 48px' }}>
      <div className="card">
        <div className="card-head" style={{ background: 'var(--surface-2)' }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
            <CalendarDays size={20} style={{ color: 'var(--brand)' }} />
            <div>
              <h1 style={{ margin: 0, fontSize: 18, fontWeight: 800 }}>Bankett- &amp; Veranstaltungsanfrage</h1>
              <div style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>
                Sodhi Gastro Group · Tegeler Seeterrassen · Restaurant Neumanns · Neffes
              </div>
            </div>
          </div>
          <a className="btn btn-sm" href="/">Back to Statera</a>
        </div>

        <div className="card-pad">
          {submitted ? (
            <div style={{ textAlign: 'center', padding: 24 }}>
              <CheckCircle2 size={36} style={{ color: 'var(--ok)', marginBottom: 10 }} />
              <h2 style={{ margin: '0 0 8px' }}>Vielen Dank für Ihre Anfrage!</h2>
              <p style={{ color: 'var(--ink-muted)', marginBottom: 18 }}>
                Ihre Anfrage wurde direkt in CRM Pipeline (Anfrage), Belegungsplan, Team-Inbox und aktive Workflows übergeben.
              </p>
              <a className="btn btn-primary" href="/">In Statera ansehen</a>
            </div>
          ) : (
            <form onSubmit={handleSubmit} style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              {error && <div className="badge badge-danger" style={{ padding: 10 }}>{error}</div>}
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 12 }}>
                <div>
                  <label className="field-label">Ihr Name</label>
                  <input className="input" required value={name} onChange={(e) => setName(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">E-Mail</label>
                  <input className="input" type="email" required value={email} onChange={(e) => setEmail(e.target.value)} />
                </div>
              </div>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 12 }}>
                <div>
                  <label className="field-label">Telefon / WhatsApp</label>
                  <input className="input" placeholder="+49151..." value={phone} onChange={(e) => setPhone(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">Anlass</label>
                  <select className="select" value={eventType} onChange={(e) => setEventType(e.target.value)}>
                    <option value="Hochzeit">Hochzeit</option>
                    <option value="Firmenfeier">Firmenfeier</option>
                    <option value="Tagung">Tagung / Konferenz</option>
                    <option value="Geburtstag">Geburtstag / Privatfeier</option>
                  </select>
                </div>
              </div>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 12 }}>
                <div>
                  <label className="field-label">Standort</label>
                  <select className="select" value={venue} onChange={(e) => setVenue(e.target.value)}>
                    <option value="Tegeler Seeterrassen">Tegeler Seeterrassen</option>
                    <option value="Restaurant Neumanns">Restaurant Neumanns</option>
                    <option value="Neffes">Neffes</option>
                  </select>
                </div>
                <div>
                  <label className="field-label">Wunschraum</label>
                  <select className="select" value={room} onChange={(e) => setRoom(e.target.value)}>
                    <option value="Palais + Galerie">Palais + Galerie (bis 750 Pers.)</option>
                    <option value="Kleiner Saal">Kleiner Saal (bis 250 Pers.)</option>
                    <option value="Humboldtsaal">Humboldtsaal (bis 160 Pers.)</option>
                    <option value="Konferenzraum">Konferenzraum (bis 90 Pers.)</option>
                    <option value="Kaminzimmer">Kaminzimmer (Neumanns)</option>
                    <option value="Gastraum">Gastraum (Neffes)</option>
                  </select>
                </div>
              </div>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 12 }}>
                <div>
                  <label className="field-label">Wunschdatum</label>
                  <input type="date" className="input num" required value={date} onChange={(e) => setDate(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">Gästezahl (ca.)</label>
                  <input type="number" className="input num" min={2} value={guests} onChange={(e) => setGuests(e.target.value)} />
                </div>
              </div>
              <div>
                <label className="field-label">Wünsche / Nachricht</label>
                <textarea className="textarea" placeholder="Menüwünsche, Sektempfang, Technik..." value={message} onChange={(e) => setMessage(e.target.value)} />
              </div>
              <label style={{ display: 'flex', alignItems: 'center', gap: 8, fontSize: 13 }}>
                <input type="checkbox" checked={consent} onChange={(e) => setConsent(e.target.checked)} />
                DSGVO-Einwilligung: Ich bin einverstanden, zur Angebotsabstimmung per E-Mail oder WhatsApp kontaktiert zu werden.
              </label>
              <button type="submit" className="btn btn-primary btn-lg">
                <Send size={15} /> Unverbindliche Anfrage senden
              </button>
            </form>
          )}
        </div>
      </div>
    </div>
  );
}
