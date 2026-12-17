import { useEffect, useState } from 'react';
import { CalendarDays, CheckCircle2, FileInput, Send } from 'lucide-react';
import type { CustomForm } from '../types';

async function postPublicJson(url: string, body: unknown): Promise<void> {
  const res = await fetch(url, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  });
  if (!res.ok) {
    const data = await res.json().catch(() => ({ error: `HTTP ${res.status}` }));
    throw new Error((data as { error?: string }).error || `HTTP ${res.status}`);
  }
}

interface Props {
  slug?: string;
}

export function PublicEnquiryView({ slug = 'banquet-enquiry' }: Props) {
  const [customForm, setCustomForm] = useState<CustomForm | null>(null);
  const [formLoaded, setFormLoaded] = useState(false);
  const [answers, setAnswers] = useState<Record<string, string>>({});

  const [venueRooms, setVenueRooms] = useState<Array<{ venue_name: string; room_name: string; capacity_seated: number }>>([]);
  const [name, setName] = useState('');
  const [email, setEmail] = useState('');
  const [phone, setPhone] = useState('');
  const [venue, setVenue] = useState('');
  const [room, setRoom] = useState('');
  const [eventType, setEventType] = useState('Hochzeit');
  const [guests, setGuests] = useState('100');
  const [date, setDate] = useState(() => new Intl.DateTimeFormat('en-CA', { timeZone: 'Europe/Berlin' }).format(new Date()));
  const [message, setMessage] = useState('');
  const [consent, setConsent] = useState(false);
  const [submitted, setSubmitted] = useState(false);
  const [error, setError] = useState('');

  const isCustomSlug = slug && slug !== 'banquet-enquiry';

  useEffect(() => {
    if (isCustomSlug) return;
    void fetch('/api/v2/public/slots')
      .then((r) => r.json())
      .then((d: { slots?: Array<{ venue_name: string; room_name: string; capacity_seated: number }> }) => {
        const seen = new Set<string>();
        const unique: Array<{ venue_name: string; room_name: string; capacity_seated: number }> = [];
        for (const s of d.slots ?? []) {
          const key = `${s.venue_name}::${s.room_name}`;
          if (!seen.has(key)) {
            seen.add(key);
            unique.push({ venue_name: s.venue_name, room_name: s.room_name, capacity_seated: s.capacity_seated });
          }
        }
        setVenueRooms(unique);
        if (unique.length > 0) {
          setVenue((cur) => cur || unique[0].venue_name);
          setRoom((cur) => cur || unique[0].room_name);
        }
      })
      .catch(() => setVenueRooms([]));
  }, [isCustomSlug]);

  useEffect(() => {
    if (!isCustomSlug) {
      setFormLoaded(true);
      return;
    }
    setFormLoaded(false);
    void fetch(`/api/v2/public/forms/${encodeURIComponent(slug)}`)
      .then((r) => (r.ok ? r.json() : { ok: false }))
      .then((d: { ok?: boolean; form?: CustomForm }) => {
        setCustomForm(d.ok && d.form ? d.form : null);
      })
      .catch(() => setCustomForm(null))
      .finally(() => setFormLoaded(true));
  }, [slug, isCustomSlug]);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setError('');
    if (isCustomSlug && (!formLoaded || !customForm)) {
      return;
    }
    try {
      if (isCustomSlug && customForm) {
        await postPublicJson(`/api/v2/public/forms/${encodeURIComponent(slug)}/submit`, {
          name: name.trim(),
          email: email.trim(),
          phone: phone.trim(),
          answers,
        });
      } else {
        await postPublicJson('/api/v2/public/enquiry', {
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

  if (isCustomSlug && !formLoaded) {
    return (
      <main style={{ maxWidth: 640, margin: '36px auto', padding: '0 16px 48px' }}>
        <div className="skeleton" style={{ height: 260 }} />
      </main>
    );
  }

  if (isCustomSlug && !customForm) {
    return (
      <main style={{ maxWidth: 640, margin: '36px auto', padding: '0 16px 48px' }}>
        <div className="card card-pad" style={{ textAlign: 'center', display: 'flex', flexDirection: 'column', gap: 10, alignItems: 'center' }}>
          <h1 style={{ margin: 0, fontSize: 18 }}>404: Form Not Found</h1>
          <p style={{ margin: 0, color: 'var(--ink-muted)', fontSize: 13 }}>
            No published form exists for <code>/forms/{slug}</code>.
          </p>
          <a className="btn btn-primary btn-sm" href="/">Back to Statera</a>
        </div>
      </main>
    );
  }

  if (isCustomSlug && customForm) {
    let fields: { label: string; type?: string; required?: boolean }[] = [];
    try {
      const parsed: unknown = JSON.parse(customForm.fields_json);
      fields = Array.isArray(parsed)
        ? (parsed as { label: string; type?: string; required?: boolean }[])
        : [];
    } catch {
      fields = [];
    }
    return (
      <main style={{ maxWidth: 640, margin: '36px auto', padding: '0 16px 48px' }}>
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
      </main>
    );
  }

  return (
    <main style={{ maxWidth: 660, margin: '36px auto', padding: '0 16px 48px' }}>
      <div className="card">
        <div className="card-head" style={{ background: 'var(--surface-2)' }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
            <CalendarDays size={20} style={{ color: 'var(--brand)' }} />
            <div>
              <h1 style={{ margin: 0, fontSize: 18, fontWeight: 800 }}>Bankett- &amp; Veranstaltungsanfrage</h1>
              <div style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>
                Direkte Online-Anfrage · Echtzeit-Prüfung &amp; DSGVO-konforme CRM-Übergabe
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
                  <input className="input" aria-label="+49151" placeholder="+49151..." value={phone} onChange={(e) => setPhone(e.target.value)} />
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
                  <select
                    className="select"
                    value={venue}
                    onChange={(e) => {
                      const nextV = e.target.value;
                      setVenue(nextV);
                      const firstRoom = venueRooms.find((r) => r.venue_name === nextV)?.room_name ?? '';
                      setRoom(firstRoom);
                    }}
                  >
                    {Array.from(new Set(venueRooms.map((r) => r.venue_name))).map((vn) => (
                      <option key={vn} value={vn}>{vn}</option>
                    ))}
                  </select>
                </div>
                <div>
                  <label className="field-label">Wunschraum</label>
                  <select className="select" value={room} onChange={(e) => setRoom(e.target.value)}>
                    {venueRooms
                      .filter((r) => !venue || r.venue_name === venue)
                      .map((r) => (
                        <option key={`${r.venue_name}-${r.room_name}`} value={r.room_name}>
                          {r.room_name}{r.capacity_seated > 0 ? ` (bis ${r.capacity_seated} Pers.)` : ''}
                        </option>
                      ))}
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
                <textarea className="textarea" aria-label="Menüwünsche, Sektempfang, Technik" placeholder="Menüwünsche, Sektempfang, Technik..." value={message} onChange={(e) => setMessage(e.target.value)} />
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
    </main>
  );
}
