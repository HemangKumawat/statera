import { useEffect, useState } from 'react';
import { CalendarDays, CheckCircle2, Clock, Send, Users, UtensilsCrossed } from 'lucide-react';
import { postJson } from '../api';

interface TableSlotItem {
  table_id: number;
  venue_name: string;
  floor_name: string;
  table_label: string;
  seats: number;
  date: string;
  start: string;
  end: string;
  available: boolean;
  reason: string;
}

interface LiveOccupancy {
  guests_inside_now: number;
  total_seats: number;
  occupied_tables: number;
  booked_tables: number;
  empty_tables: number;
}

interface BanquetSlotItem {
  venue_name: string;
  room_name: string;
  capacity_seated: number;
  capacity_standing?: number;
  date: string;
  start: string;
  end: string;
  available: boolean;
}

const TODAY_ISO = new Date().toISOString().slice(0, 10);

export function PublicBookView() {
  const [mode, setMode] = useState<'table' | 'banquet'>('table');
  const [date, setDate] = useState(TODAY_ISO);
  const [partySize, setPartySize] = useState('2');

  const [tableVenues, setTableVenues] = useState<string[]>([]);
  const [tableVenue, setTableVenue] = useState('');
  const [tableSlots, setTableSlots] = useState<TableSlotItem[]>([]);
  const [occupancy, setOccupancy] = useState<LiveOccupancy | null>(null);
  const [selTable, setSelTable] = useState<TableSlotItem | null>(null);

  const [banquetVenues, setBanquetVenues] = useState<string[]>([]);
  const [banquetVenue, setBanquetVenue] = useState('');
  const [banquetSlots, setBanquetSlots] = useState<BanquetSlotItem[]>([]);
  const [selBanquet, setSelBanquet] = useState<BanquetSlotItem | null>(null);

  const [name, setName] = useState('');
  const [email, setEmail] = useState('');
  const [phone, setPhone] = useState('');
  const [guests, setGuests] = useState('60');
  const [submittedMsg, setSubmittedMsg] = useState('');
  const [error, setError] = useState('');

  useEffect(() => {
    if (mode !== 'table') return;
    const qs = new URLSearchParams({ date, party_size: partySize });
    if (tableVenue) qs.set('venue', tableVenue);
    void fetch(`/api/v2/public/tables?${qs.toString()}`)
      .then((r) => r.json())
      .then((d: { venues?: string[]; venue?: string; live_occupancy?: LiveOccupancy; slots?: TableSlotItem[] }) => {
        if (d.venues && d.venues.length > 0) {
          setTableVenues(d.venues);
          if (!tableVenue && d.venue) setTableVenue(d.venue);
        }
        setOccupancy(d.live_occupancy ?? null);
        setTableSlots(d.slots ?? []);
        setSelTable(null);
      })
      .catch(() => setTableSlots([]));
  }, [mode, date, tableVenue, partySize]);

  useEffect(() => {
    if (mode !== 'banquet') return;
    const qs = new URLSearchParams({ date });
    if (banquetVenue) qs.set('venue', banquetVenue);
    void fetch(`/api/v2/public/slots?${qs.toString()}`)
      .then((r) => r.json())
      .then((d: { venues?: string[]; slots?: BanquetSlotItem[] }) => {
        if (d.venues && d.venues.length > 0) {
          setBanquetVenues(d.venues);
          if (!banquetVenue) setBanquetVenue(d.venues[0]);
        }
        setBanquetSlots(d.slots ?? []);
        setSelBanquet(null);
      })
      .catch(() => setBanquetSlots([]));
  }, [mode, date, banquetVenue]);

  const handleBookTable = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!selTable) return;
    setError('');
    try {
      await postJson('/api/v2/public/table-book', {
        table_id: selTable.table_id,
        guest_name: name.trim(),
        guest_email: email.trim(),
        guest_phone: phone.trim(),
        party_size: Number.parseInt(partySize, 10) || 2,
        date: selTable.date,
        start: selTable.start,
        end: selTable.end,
        dsgvo_consent: true,
      });
      setSubmittedMsg(
        `${selTable.table_label} (${selTable.venue_name}) is now auto-marked Booked for ${selTable.date}, ${selTable.start}–${selTable.end} (${partySize} guests). Once paid in POS, it flips automatically back to Empty.`
      );
    } catch (err) {
      setError(String(err));
    }
  };

  const handleBookBanquet = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!selBanquet) return;
    setError('');
    try {
      await postJson('/api/v2/public/enquiry', {
        name: name.trim(),
        email: email.trim(),
        phone: phone.trim(),
        venue_name: selBanquet.venue_name,
        room_name: selBanquet.room_name,
        event_type: 'Self-Service Buchung',
        guests: Number.parseInt(guests, 10) || 40,
        event_date: selBanquet.date,
        slot_start: selBanquet.start,
        slot_end: selBanquet.end,
        message: `Online Slot ${selBanquet.start}–${selBanquet.end} über /book`,
        utm_source: 'public-book-picker',
        dsgvo_consent: true,
      });
      setSubmittedMsg(
        `Banquet enquiry for ${selBanquet.room_name} (${selBanquet.date}, ${selBanquet.start}–${selBanquet.end}) saved live into CRM & Banquet Calendar.`
      );
    } catch (err) {
      setError(String(err));
    }
  };

  return (
    <main style={{ maxWidth: 880, margin: '36px auto', padding: '0 16px 48px' }}>
      <div className="card">
        <div className="card-head" style={{ background: 'var(--surface-2)', flexWrap: 'wrap', gap: 10 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
            <CalendarDays size={20} style={{ color: 'var(--brand)' }} />
            <div>
              <h1 style={{ margin: 0, fontSize: 18, fontWeight: 800 }}>Live Table &amp; Banquet Availability</h1>
              <div style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>
                Synced live with Statera POS · Auto-Booked on Reserve · Auto-Empty on Payment
              </div>
            </div>
          </div>
          <a className="btn btn-sm" href="/">Back to Statera</a>
        </div>

        <div className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 18 }}>
          <div className="tabs" style={{ marginBottom: 0 }}>
            <button type="button" className={`tab-btn ${mode === 'table' ? 'active' : ''}`} onClick={() => { setMode('table'); setSubmittedMsg(''); setError(''); }}>
              <UtensilsCrossed size={14} /> Live Dining Table (POS-Synced)
            </button>
            <button type="button" className={`tab-btn ${mode === 'banquet' ? 'active' : ''}`} onClick={() => { setMode('banquet'); setSubmittedMsg(''); setError(''); }}>
              <CalendarDays size={14} /> Banquet &amp; Hall Availability
            </button>
          </div>

          {submittedMsg ? (
            <div style={{ textAlign: 'center', padding: 28 }}>
              <CheckCircle2 size={38} style={{ color: 'var(--ok)', marginBottom: 10 }} />
              <h2 style={{ margin: '0 0 8px' }}>Confirmed!</h2>
              <p style={{ color: 'var(--ink-muted)', marginBottom: 16 }}>{submittedMsg}</p>
              <div style={{ display: 'flex', justifyContent: 'center', gap: 8 }}>
                <button type="button" className="btn" onClick={() => { setSubmittedMsg(''); setSelTable(null); setSelBanquet(null); }}>
                  Book Another
                </button>
                <a className="btn btn-primary" href="/?view=pos">View Live on POS Floor</a>
              </div>
            </div>
          ) : mode === 'table' ? (
            <>
              {occupancy && (
                <div style={{ display: 'flex', alignItems: 'center', gap: 10, flexWrap: 'wrap', padding: '10px 12px', borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', fontSize: 12.5 }}>
                  <Users size={15} style={{ color: 'var(--brand)' }} />
                  <strong>Live inside now: {occupancy.guests_inside_now} / {occupancy.total_seats} guests</strong>
                  <span className="badge badge-ok">{occupancy.empty_tables} empty tables</span>
                  <span className="badge badge-warn">{occupancy.booked_tables} booked</span>
                  <span className="badge badge-brand">{occupancy.occupied_tables} seated</span>
                </div>
              )}

              <div style={{ display: 'grid', gridTemplateColumns: '1.2fr 1fr 120px', gap: 12 }}>
                <div>
                  <label className="field-label">Venue</label>
                  <select className="select" value={tableVenue} onChange={(e) => setTableVenue(e.target.value)}>
                    {tableVenues.map((v) => (
                      <option key={v} value={v}>{v}</option>
                    ))}
                  </select>
                </div>
                <div>
                  <label className="field-label">Date</label>
                  <input type="date" className="input num" value={date} onChange={(e) => setDate(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">Guests</label>
                  <select className="select num" value={partySize} onChange={(e) => setPartySize(e.target.value)}>
                    {[1, 2, 3, 4, 5, 6, 8].map((n) => (
                      <option key={n} value={String(n)}>{n} guests</option>
                    ))}
                  </select>
                </div>
              </div>

              <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(210px, 1fr))', gap: 10 }}>
                {tableSlots.map((s) => {
                  const isSel = selTable?.table_id === s.table_id && selTable.start === s.start;
                  return (
                    <button
                      key={`${s.table_id}-${s.start}`}
                      type="button"
                      disabled={!s.available}
                      onClick={() => setSelTable(s)}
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
                      <div style={{ fontWeight: 700, fontSize: 13.5 }}>{s.table_label} · {s.floor_name}</div>
                      <div className="num" style={{ fontSize: 12, display: 'flex', alignItems: 'center', gap: 4, marginTop: 4 }}>
                        <Clock size={12} /> {s.start}–{s.end}
                      </div>
                      <div style={{ display: 'flex', justifyContent: 'space-between', width: '100%', marginTop: 6, fontSize: 11.5 }}>
                        <span style={{ display: 'flex', alignItems: 'center', gap: 3, color: 'var(--ink-muted)' }}>
                          <Users size={11} /> up to {s.seats} seats
                        </span>
                        <span className={`badge ${s.available ? 'badge-ok' : s.reason === 'occupied_now' ? 'badge-brand' : 'badge-warn'}`}>
                          {s.available ? 'Frei' : s.reason === 'occupied_now' ? 'Seated' : 'Booked'}
                        </span>
                      </div>
                    </button>
                  );
                })}
              </div>

              {selTable && (
                <form onSubmit={(e) => void handleBookTable(e)} style={{ display: 'flex', flexDirection: 'column', gap: 12, padding: 14, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--border)' }}>
                  <div style={{ fontWeight: 700 }}>
                    Reserve {selTable.table_label} · {selTable.date} ({selTable.start}–{selTable.end}) · {partySize} guests
                  </div>
                  {error && <div className="badge badge-danger">{error}</div>}
                  <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr 1fr', gap: 10 }}>
                    <input className="input" required placeholder="Your Name" value={name} onChange={(e) => setName(e.target.value)} />
                    <input className="input" required type="email" placeholder="Email" value={email} onChange={(e) => setEmail(e.target.value)} />
                    <input className="input" placeholder="Phone / WhatsApp" value={phone} onChange={(e) => setPhone(e.target.value)} />
                  </div>
                  <button type="submit" className="btn btn-primary btn-lg">
                    <Send size={15} /> Book Table Now (Auto-Updates POS)
                  </button>
                </form>
              )}
            </>
          ) : (
            <>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 12 }}>
                <div>
                  <label className="field-label">Venue</label>
                  <select className="select" value={banquetVenue} onChange={(e) => setBanquetVenue(e.target.value)}>
                    {banquetVenues.map((v) => (
                      <option key={v} value={v}>{v}</option>
                    ))}
                  </select>
                </div>
                <div>
                  <label className="field-label">Event Date</label>
                  <input type="date" className="input num" value={date} onChange={(e) => setDate(e.target.value)} />
                </div>
              </div>

              <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(220px, 1fr))', gap: 10 }}>
                {banquetSlots.map((s, idx) => {
                  const isSel = selBanquet === s;
                  return (
                    <button
                      key={idx}
                      type="button"
                      disabled={!s.available}
                      onClick={() => setSelBanquet(s)}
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
                          {s.capacity_seated > 0 ? `${s.capacity_seated} seated` : `${s.capacity_standing ?? 80} standing`}
                        </span>
                        <span className={`badge ${s.available ? 'badge-ok' : 'badge-danger'}`}>
                          {s.available ? 'Frei' : 'Belegt'}
                        </span>
                      </div>
                    </button>
                  );
                })}
              </div>

              {selBanquet && (
                <form onSubmit={(e) => void handleBookBanquet(e)} style={{ display: 'flex', flexDirection: 'column', gap: 12, padding: 14, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--border)' }}>
                  <div style={{ fontWeight: 700 }}>
                    Selected Hall: {selBanquet.room_name} · {selBanquet.date} ({selBanquet.start}–{selBanquet.end})
                  </div>
                  {error && <div className="badge badge-danger">{error}</div>}
                  <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
                    <input className="input" required placeholder="Your Name" value={name} onChange={(e) => setName(e.target.value)} />
                    <input className="input" required type="email" placeholder="Email" value={email} onChange={(e) => setEmail(e.target.value)} />
                  </div>
                  <div style={{ display: 'grid', gridTemplateColumns: '1fr 140px', gap: 10 }}>
                    <input className="input" placeholder="Phone / WhatsApp" value={phone} onChange={(e) => setPhone(e.target.value)} />
                    <input className="input num" type="number" min={2} value={guests} onChange={(e) => setGuests(e.target.value)} placeholder="Guests" />
                  </div>
                  <button type="submit" className="btn btn-primary btn-lg">
                    <Send size={15} /> Request Banquet Slot
                  </button>
                </form>
              )}
            </>
          )}
        </div>
      </div>
    </main>
  );
}
