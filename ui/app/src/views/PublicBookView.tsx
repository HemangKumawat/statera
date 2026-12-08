import { useEffect, useState } from 'react';
import { CalendarDays, CheckCircle2, Clock, Send, Users } from 'lucide-react';
import { postJson } from '../api';

interface SlotItem {
  venue_name: string;
  room_name: string;
  capacity_seated: number;
  capacity_standing?: number;
  date: string;
  start: string;
  end: string;
  available: boolean;
}

export function PublicBookView() {
  const [date, setDate] = useState('2026-12-18');
  const [venue, setVenue] = useState('Tegeler Seeterrassen');
  const [slots, setSlots] = useState<SlotItem[]>([]);
  const [selected, setSelected] = useState<SlotItem | null>(null);
  const [name, setName] = useState('');
  const [email, setEmail] = useState('');
  const [phone, setPhone] = useState('');
  const [guests, setGuests] = useState('80');
  const [submitted, setSubmitted] = useState(false);
  const [error, setError] = useState('');

  useEffect(() => {
    void fetch(`/api/v2/public/slots?date=${encodeURIComponent(date)}&venue=${encodeURIComponent(venue)}`)
      .then((r) => r.json())
      .then((d: { slots?: SlotItem[] }) => {
        setSlots(d.slots ?? []);
        setSelected(null);
      })
      .catch(() => setSlots([]));
  }, [date, venue]);

  const handleBook = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!selected) return;
    setError('');
    try {
      await postJson('/api/v2/public/enquiry', {
        name: name.trim(),
        email: email.trim(),
        phone: phone.trim(),
        venue_name: selected.venue_name,
        room_name: selected.room_name,
        event_type: 'Self-Service Buchung',
        guests: Number.parseInt(guests, 10) || 40,
        event_date: selected.date,
        message: `Online Slot ${selected.start}–${selected.end} reserviert über /book`,
        utm_source: 'public-book-picker',
        dsgvo_consent: true,
      });
      setSubmitted(true);
    } catch (err) {
      setError(String(err));
    }
  };

  return (
    <div style={{ maxWidth: 820, margin: '36px auto', padding: '0 16px 48px' }}>
      <div className="card">
        <div className="card-head" style={{ background: 'var(--surface-2)' }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
            <CalendarDays size={20} style={{ color: 'var(--brand)' }} />
            <div>
              <h1 style={{ margin: 0, fontSize: 18, fontWeight: 800 }}>Live Raum- &amp; Bankett-Verfügbarkeit</h1>
              <div style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>
                Sodhi Gastro Group · Echtzeit-Abgleich mit sodi_banquet Overlap Guard
              </div>
            </div>
          </div>
          <a className="btn btn-sm" href="/">Back to Statera</a>
        </div>

        <div className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 18 }}>
          {submitted ? (
            <div style={{ textAlign: 'center', padding: 28 }}>
              <CheckCircle2 size={38} style={{ color: 'var(--ok)', marginBottom: 10 }} />
              <h2 style={{ margin: '0 0 8px' }}>Slot angefragt!</h2>
              <p style={{ color: 'var(--ink-muted)', marginBottom: 16 }}>
                Ihre Buchungsanfrage für <strong>{selected?.room_name}</strong> ({selected?.date}, {selected?.start}–{selected?.end}) wurde live im CRM &amp; Belegungsplan angelegt.
              </p>
              <a className="btn btn-primary" href="/">In Statera öffnen</a>
            </div>
          ) : (
            <>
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
                  <label className="field-label">Wunschdatum</label>
                  <input type="date" className="input num" value={date} onChange={(e) => setDate(e.target.value)} />
                </div>
              </div>

              <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(220px, 1fr))', gap: 10 }}>
                {slots.map((s, idx) => {
                  const isSel = selected === s;
                  return (
                    <button
                      key={idx}
                      type="button"
                      disabled={!s.available}
                      onClick={() => setSelected(s)}
                      className="btn"
                      style={{
                        height: 'auto',
                        flexDirection: 'column',
                        alignItems: 'flex-start',
                        padding: 12,
                        textAlign: 'left',
                        opacity: s.available ? 1 : 0.45,
                        borderColor: isSel ? 'var(--brand)' : undefined,
                        background: isSel ? 'var(--brand-soft)' : undefined,
                      }}
                    >
                      <div style={{ fontWeight: 700, fontSize: 13.5 }}>{s.room_name}</div>
                      <div className="num" style={{ fontSize: 12, display: 'flex', alignItems: 'center', gap: 4, marginTop: 4 }}>
                        <Clock size={12} /> {s.start}–{s.end}
                      </div>
                      <div style={{ display: 'flex', justifyContent: 'space-between', width: '100%', marginTop: 6, fontSize: 11.5 }}>
                        <span style={{ display: 'flex', alignItems: 'center', gap: 3, color: 'var(--ink-muted)' }}>
                          <Users size={11} />{' '}
                          {s.capacity_seated > 0
                            ? `${s.capacity_seated} seated`
                            : `${s.capacity_standing ?? 80} standing`}
                        </span>
                        <span className={`badge ${s.available ? 'badge-ok' : 'badge-danger'}`}>
                          {s.available ? 'Frei' : 'Belegt'}
                        </span>
                      </div>
                    </button>
                  );
                })}
              </div>

              {selected && (
                <form onSubmit={handleBook} style={{ display: 'flex', flexDirection: 'column', gap: 12, padding: 14, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--border)' }}>
                  <div style={{ fontWeight: 700 }}>
                    Gewählter Slot: {selected.room_name} · {selected.date} ({selected.start}–{selected.end})
                  </div>
                  {error && <div className="badge badge-danger">{error}</div>}
                  <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
                    <input className="input" required placeholder="Ihr Name" value={name} onChange={(e) => setName(e.target.value)} />
                    <input className="input" required type="email" placeholder="E-Mail" value={email} onChange={(e) => setEmail(e.target.value)} />
                  </div>
                  <div style={{ display: 'grid', gridTemplateColumns: '1fr 140px', gap: 10 }}>
                    <input className="input" placeholder="Telefon / WhatsApp" value={phone} onChange={(e) => setPhone(e.target.value)} />
                    <input className="input num" type="number" min={2} value={guests} onChange={(e) => setGuests(e.target.value)} placeholder="Gäste" />
                  </div>
                  <button type="submit" className="btn btn-primary btn-lg">
                    <Send size={15} /> Slot unverbindlich anfragen
                  </button>
                </form>
              )}
            </>
          )}
        </div>
      </div>
    </div>
  );
}
