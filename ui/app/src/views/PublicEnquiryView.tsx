import { useEffect, useState } from 'react';
import { CalendarDays, CheckCircle2, FileInput, Send } from 'lucide-react';
import { PublicLegalFooter } from '../components/PublicLegalFooter';
import type { CustomForm } from '../types';

import { postPublicJson } from '../api';

interface Props {
  slug?: string;
}

export function PublicEnquiryView({ slug = '' }: Props) {
  const [customForm, setCustomForm] = useState<CustomForm | null>(null);
  const [companyId, setCompanyId] = useState<number | null>(null);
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
  const [loadErr, setLoadErr] = useState('');
  const [reloadKey, setReloadKey] = useState(0);

  const cleanSlug = slug.trim();
  const isCustomSlug = Boolean(cleanSlug && cleanSlug !== 'banquet-enquiry');

  useEffect(() => {
    if (isCustomSlug) return;
    const controller = new AbortController();
    setLoadErr('');
    void fetch('/api/v2/public/slots', { signal: controller.signal })
      .then((r) => {
        if (!r.ok) throw new Error(`HTTP ${r.status}`);
        return r.json();
      })
      .then((d: { slots?: Array<{ venue_name: string; room_name: string; capacity_seated: number }> }) => {
        if (controller.signal.aborted) return;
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
      .catch(() => {
        if (!controller.signal.aborted) {
          setVenueRooms([]);
          setLoadErr('Räume konnten momentan nicht geladen werden. Sie können Ihre Anfrage trotzdem senden oder erneut laden.');
        }
      });
    return () => controller.abort();
  }, [isCustomSlug, reloadKey]);

  useEffect(() => {
    if (!isCustomSlug) {
      setCustomForm(null);
      setFormLoaded(true);
      return;
    }
    const controller = new AbortController();
    setCustomForm(null);
    setCompanyId(null);
    setFormLoaded(false);
    setLoadErr('');
    void fetch(`/api/v2/public/forms/${encodeURIComponent(slug)}`, { signal: controller.signal })
      .then((r) => {
        if (r.status === 404) return { ok: false };
        if (!r.ok) throw new Error(`HTTP ${r.status}`);
        return r.json();
      })
      .then((d: { ok?: boolean; company_id?: number; form?: CustomForm & { company_id?: number } }) => {
        if (!controller.signal.aborted) {
          setCustomForm(d.ok && d.form ? d.form : null);
          setCompanyId(d.company_id ?? d.form?.company_id ?? null);
        }
      })
      .catch(() => {
        if (!controller.signal.aborted) {
          setCustomForm(null);
          setLoadErr('Das Formular konnte vorübergehend nicht geladen werden. Bitte versuchen Sie es erneut.');
        }
      })
      .finally(() => {
        if (!controller.signal.aborted) setFormLoaded(true);
      });
    return () => controller.abort();
  }, [slug, isCustomSlug, reloadKey]);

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

  if (!cleanSlug) {
    return (
      <main style={{ maxWidth: 640, margin: '36px auto', padding: '0 16px 48px' }}>
        <div role={loadErr ? 'alert' : undefined} className="card card-pad" style={{ textAlign: 'center', display: 'flex', flexDirection: 'column', gap: 10, alignItems: 'center' }}>
          <h1 style={{ margin: 0, fontSize: 18 }}>Form Link Required</h1>
          <p style={{ margin: 0, color: 'var(--ink-muted)', fontSize: 13 }}>
            Open a published form URL such as <code>/forms/&lt;form-slug&gt;</code>.
          </p>
        </div>
        <PublicLegalFooter companyId={companyId} />
      </main>
    );
  }

  if (isCustomSlug && !formLoaded) {
    return (
      <main style={{ maxWidth: 640, margin: '36px auto', padding: '0 16px 48px' }}>
        <div className="skeleton" style={{ height: 260 }} />
        <PublicLegalFooter companyId={companyId} />
      </main>
    );
  }

  if (isCustomSlug && !customForm) {
    return (
      <main style={{ maxWidth: 640, margin: '36px auto', padding: '0 16px 48px' }}>
        <div role={loadErr ? 'alert' : undefined} className="card card-pad" style={{ textAlign: 'center', display: 'flex', flexDirection: 'column', gap: 10, alignItems: 'center' }}>
          <h1 style={{ margin: 0, fontSize: 18 }}>{loadErr ? 'Formular vorübergehend nicht erreichbar' : '404: Form Not Found'}</h1>
          <p style={{ margin: 0, color: 'var(--ink-muted)', fontSize: 13 }}>
            {loadErr || <>No published form exists for <code>/forms/{slug}</code>.</>}
          </p>
          {loadErr && (
            <button type="button" className="btn btn-sm btn-primary" onClick={() => setReloadKey((k) => k + 1)}>
              Erneut laden
            </button>
          )}
        </div>
        <PublicLegalFooter companyId={companyId} />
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
          </div>
          <div className="card-pad">
            {submitted ? (
              <div style={{ textAlign: 'center', padding: 24 }}>
                <CheckCircle2 size={36} style={{ color: 'var(--ok)', marginBottom: 10 }} />
                <h2 style={{ margin: '0 0 8px' }}>Vielen Dank!</h2>
                <p style={{ color: 'var(--ink-muted)', marginBottom: 18 }}>
                  Ihre Anfrage wurde erfolgreich übermittelt. Unser Team meldet sich zeitnah bei Ihnen.
                </p>
                <button type="button" className="btn btn-sm" onClick={() => setSubmitted(false)}>
                  Weitere Anfrage senden
                </button>
              </div>
            ) : (
              <form onSubmit={handleSubmit} style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
                {error && <div role="alert" className="badge badge-danger">{error}</div>}
                <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
                  <div>
                    <label htmlFor="cf-name" className="field-label">Name</label>
                    <input id="cf-name" className="input" required value={name} onChange={(e) => setName(e.target.value)} />
                  </div>
                  <div>
                    <label htmlFor="cf-email" className="field-label">E-Mail</label>
                    <input id="cf-email" className="input" type="email" required value={email} onChange={(e) => setEmail(e.target.value)} />
                  </div>
                </div>
                {fields.map((f, idx) => (
                  <div key={idx}>
                    <label htmlFor={`cf-field-${idx}`} className="field-label">{f.label}</label>
                    <input
                      id={`cf-field-${idx}`}
                      aria-label={f.label}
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
          <PublicLegalFooter companyId={companyId} />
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
                Direkte Online-Anfrage · Unverbindliche Terminprüfung
              </div>
            </div>
          </div>
        </div>

        <div className="card-pad">
          {submitted ? (
            <div style={{ textAlign: 'center', padding: 24 }}>
              <CheckCircle2 size={36} style={{ color: 'var(--ok)', marginBottom: 10 }} />
              <h2 style={{ margin: '0 0 8px' }}>Vielen Dank für Ihre Anfrage!</h2>
              <p style={{ color: 'var(--ink-muted)', marginBottom: 18 }}>
                Wir haben Ihre Veranstaltungsanfrage erhalten und melden uns kurzfristig mit einem persönlichen Angebot.
              </p>
              <button type="button" className="btn btn-sm" onClick={() => setSubmitted(false)}>
                Weitere Anfrage senden
              </button>
            </div>
          ) : (
            <form onSubmit={handleSubmit} style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              {loadErr && (
                <div role="alert" style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, padding: '8px 10px', borderRadius: 'var(--radius-sm)', background: 'var(--danger-soft)', color: 'var(--danger)', fontSize: 12.5 }}>
                  <span>{loadErr}</span>
                  <button type="button" className="btn btn-sm" onClick={() => setReloadKey((k) => k + 1)}>Neu laden</button>
                </div>
              )}
              {error && <div role="alert" className="badge badge-danger" style={{ padding: 10 }}>{error}</div>}
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 12 }}>
                <div>
                  <label htmlFor="enq-name" className="field-label">Ihr Name</label>
                  <input id="enq-name" className="input" required value={name} onChange={(e) => setName(e.target.value)} />
                </div>
                <div>
                  <label htmlFor="enq-email" className="field-label">E-Mail</label>
                  <input id="enq-email" className="input" type="email" required value={email} onChange={(e) => setEmail(e.target.value)} />
                </div>
              </div>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 12 }}>
                <div>
                  <label htmlFor="enq-phone" className="field-label">Telefon / WhatsApp</label>
                  <input id="enq-phone" className="input" placeholder="+49151..." value={phone} onChange={(e) => setPhone(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">Anlass</label>
                  <select className="select" aria-label="Anlass" value={eventType} onChange={(e) => setEventType(e.target.value)}>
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
                    aria-label="Standort"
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
                  <select className="select" aria-label="Wunschraum" value={room} onChange={(e) => setRoom(e.target.value)}>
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
                  <label htmlFor="enq-date" className="field-label">Wunschdatum</label>
                  <input id="enq-date" type="date" className="input num" required value={date} onChange={(e) => setDate(e.target.value)} />
                </div>
                <div>
                  <label htmlFor="enq-guests" className="field-label">Gästezahl (ca.)</label>
                  <input id="enq-guests" type="number" className="input num" min={2} value={guests} onChange={(e) => setGuests(e.target.value)} />
                </div>
              </div>
              <div>
                <label htmlFor="enq-msg" className="field-label">Wünsche / Nachricht</label>
                <textarea id="enq-msg" className="textarea" placeholder="Menüwünsche, Sektempfang, Technik..." value={message} onChange={(e) => setMessage(e.target.value)} />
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
        <PublicLegalFooter companyId={companyId} />
      </div>
    </main>
  );
}
