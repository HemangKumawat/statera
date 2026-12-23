import { useEffect, useState } from 'react';
import { CalendarDays, CheckCircle2, Clock, Send, Star, Users, UtensilsCrossed } from 'lucide-react';
import { postPublicJson } from '../api';
import { PublicLegalFooter } from '../components/PublicLegalFooter';

interface BookingSlot {
  service_name: string;
  date: string;
  start: string;
  end: string;
  turn_duration_mins: number;
  available: boolean;
  outcome: string;
  booked_covers_in_slot: number;
  max_covers_per_slot: number;
  assigned_table_ids: number[];
  assigned_table_label: string;
  combined_seats: number;
  waitlist_available: boolean;
  no_show_fee_minor: number;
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

const TODAY_ISO = new Intl.DateTimeFormat('en-CA', { timeZone: 'Europe/Berlin' }).format(new Date());
const DIETARY_CHIPS = ['Vegan', 'Vegetarisch', 'Glutenfrei', 'Nussallergie', 'Kinderstuhl', 'Geburtstag', 'Fensterplatz'];
const formatSlotOutcome = (raw: string) =>
  ({
    available: 'Available',
    waitlist_only: 'Waitlist Only',
    full: 'Fully Booked',
    no_table_fit: 'No Matching Table',
    outside_service: 'Outside Service Hours',
    closed: 'Closed',
  }[raw] ?? raw.replaceAll('_', ' ').replace(/\b\w/g, (c) => c.toUpperCase()));

export function PublicBookView() {
  const qsInit = new URLSearchParams(window.location.search);
  const isEmbed = qsInit.get('embed') === '1';
  const [mode, setMode] = useState<'table' | 'banquet'>('table');
  const [date, setDate] = useState(TODAY_ISO);
  const [partySize, setPartySize] = useState('2');

  const [tableVenues, setTableVenues] = useState<string[]>([]);
  const [tableVenue, setTableVenue] = useState(qsInit.get('venue') ?? '');
  const [slots, setSlots] = useState<BookingSlot[]>([]);
  const [rating, setRating] = useState<{ avg: number; count: number } | null>(null);
  const [occupancy, setOccupancy] = useState<{ guests_inside_now: number; total_seats: number } | null>(null);
  const [selSlot, setSelSlot] = useState<BookingSlot | null>(null);
  const [waitlistMode, setWaitlistMode] = useState(false);

  const [banquetVenues, setBanquetVenues] = useState<string[]>([]);
  const [banquetVenue, setBanquetVenue] = useState('');
  const [banquetSlots, setBanquetSlots] = useState<BanquetSlotItem[]>([]);
  const [selBanquet, setSelBanquet] = useState<BanquetSlotItem | null>(null);

  const [name, setName] = useState('');
  const [email, setEmail] = useState('');
  const [phone, setPhone] = useState('');
  const [selectedTags, setSelectedTags] = useState<string[]>([]);
  const [notes, setNotes] = useState('');
  const [guests, setGuests] = useState('60');
  const [marketingOptIn, setMarketingOptIn] = useState(false);
  const [submittedMsg, setSubmittedMsg] = useState('');
  const [managePath, setManagePath] = useState('');
  const [icsPath, setIcsPath] = useState('');
  const [error, setError] = useState('');
  const [reloadKey, setReloadKey] = useState(0);

  useEffect(() => {
    if (mode !== 'table') return;
    const controller = new AbortController();
    setSlots([]);
    setSelSlot(null);
    setError('');
    const qs = new URLSearchParams({ date, party_size: partySize });
    if (tableVenue) qs.set('venue', tableVenue);
    void fetch(`/api/v3/public/reservations/availability?${qs.toString()}`, { signal: controller.signal })
      .then((r) => {
        if (!r.ok) throw new Error(`HTTP ${r.status}`);
        return r.json();
      })
      .then((d: {
        venues?: string[];
        venue?: string;
        slots?: BookingSlot[];
        rating?: { avg: number; count: number };
        live_occupancy?: { guests_inside_now: number; total_seats: number };
      }) => {
        if (controller.signal.aborted) return;
        if (d.venues && d.venues.length > 0) {
          setTableVenues(d.venues);
          if (!tableVenue || !d.venues.includes(tableVenue)) {
            setTableVenue(d.venue && d.venues.includes(d.venue) ? d.venue : d.venues[0]);
          }
        }
        setSlots(d.slots ?? []);
        setRating(d.rating ?? null);
        setOccupancy(d.live_occupancy ?? null);
        setSelSlot(null);
        setWaitlistMode(false);
      })
      .catch(() => {
        if (!controller.signal.aborted) {
          setSlots([]);
          setError('Could not load available table slots. Please try again.');
        }
      });
    return () => controller.abort();
  }, [mode, date, tableVenue, partySize, reloadKey]);

  useEffect(() => {
    if (mode !== 'banquet') return;
    const controller = new AbortController();
    setBanquetSlots([]);
    setSelBanquet(null);
    setError('');
    const qs = new URLSearchParams({ date });
    if (banquetVenue) qs.set('venue', banquetVenue);
    void fetch(`/api/v2/public/slots?${qs.toString()}`, { signal: controller.signal })
      .then((r) => {
        if (!r.ok) throw new Error(`HTTP ${r.status}`);
        return r.json();
      })
      .then((d: { venues?: string[]; slots?: BanquetSlotItem[] }) => {
        if (controller.signal.aborted) return;
        if (d.venues && d.venues.length > 0) {
          setBanquetVenues(d.venues);
          if (!banquetVenue || !d.venues.includes(banquetVenue)) setBanquetVenue(d.venues[0]);
        }
        setBanquetSlots(d.slots ?? []);
        setSelBanquet(null);
      })
      .catch(() => {
        if (!controller.signal.aborted) {
          setBanquetSlots([]);
          setError('Could not load available event spaces. Please try again.');
        }
      });
    return () => controller.abort();
  }, [mode, date, banquetVenue, reloadKey]);

  const toggleTag = (tag: string) => {
    setSelectedTags((cur) => (cur.includes(tag) ? cur.filter((x) => x !== tag) : [...cur, tag]));
  };

  const handleBookTable = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!selSlot) return;
    setError('');
    try {
      if (waitlistMode || !selSlot.available) {
        await postPublicJson('/api/v3/public/waitlist', {
          venue_name: tableVenue || tableVenues[0] || '',
          res_date: selSlot.date,
          desired_time: selSlot.start,
          guest_name: name.trim(),
          guest_email: email.trim(),
          guest_phone: phone.trim(),
          party_size: Number.parseInt(partySize, 10) || 2,
          notes: [...selectedTags, notes.trim()].filter(Boolean).join(' · '),
        });
        setManagePath('');
        setSubmittedMsg(
          `You are on the priority Waitlist for ${selSlot.date} at ${selSlot.start} (${partySize} guests). As soon as a table pays & clears, the host can seat you immediately.`
        );
      } else {
        const res = await postPublicJson<{ manage_path?: string; ics_path?: string; reservation?: { table_label: string } }>(
          '/api/v3/public/reservations/book',
          {
            venue_name: tableVenue || tableVenues[0] || '',
            res_date: selSlot.date,
            start_time: selSlot.start,
            party_size: Number.parseInt(partySize, 10) || 2,
            guest_name: name.trim(),
            guest_email: email.trim(),
            guest_phone: phone.trim(),
            dietary_tags: selectedTags.join(', '),
            notes: notes.trim(),
            dsgvo_consent: marketingOptIn,
          }
        );
        setManagePath(res.manage_path ?? '');
        setIcsPath(res.ics_path ?? '');
        setSubmittedMsg(
          `Table confirmed (${res.reservation?.table_label ?? selSlot.assigned_table_label}) for ${selSlot.date} at ${selSlot.start}–${selSlot.end} (${partySize} guests).`
        );
      }
    } catch (err) {
      setError(String(err));
    }
  };

  const handleBookBanquet = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!selBanquet) return;
    setError('');
    try {
      await postPublicJson('/api/v2/public/enquiry', {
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
        dsgvo_consent: marketingOptIn,
      });
      setManagePath('');
      setSubmittedMsg(
        `Banquet enquiry for ${selBanquet.room_name} (${selBanquet.date}, ${selBanquet.start}–${selBanquet.end}) saved live into CRM & Banquet Calendar.`
      );
    } catch (err) {
      setError(String(err));
    }
  };

  const serviceGroups = Array.from(new Set(slots.map((s) => s.service_name)));

  return (
    <main style={{ maxWidth: 880, margin: isEmbed ? '8px auto' : '32px auto', padding: '0 14px 42px' }}>
      <div className="card">
        <div className="card-head" style={{ background: 'var(--surface-2)', flexWrap: 'wrap', gap: 10 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
            <CalendarDays size={20} style={{ color: 'var(--brand)' }} />
            <div>
              <h1 style={{ margin: 0, fontSize: 18, fontWeight: 800 }}>Direct Table &amp; Banquet Reservations</h1>
              <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
                Zero Commission · Smart Table Matching &amp; Combos · Live Synced with POS Floor
              </div>
            </div>
          </div>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            {rating && rating.count > 0 && (
              <span className="badge badge-ok">
                <Star size={12} /> {rating.avg.toFixed(1)} ({rating.count} verified)
              </span>
            )}
          </div>
        </div>

        <div className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
          <div className="tabs" role="tablist" aria-label="Booking type" style={{ marginBottom: 0 }}>
            <button type="button" role="tab" aria-selected={mode === 'table'} className={`tab-btn ${mode === 'table' ? 'active' : ''}`} onClick={() => { setMode('table'); setSubmittedMsg(''); setError(''); }}>
              <UtensilsCrossed size={14} /> Reserve Dining Table
            </button>
            <button type="button" role="tab" aria-selected={mode === 'banquet'} className={`tab-btn ${mode === 'banquet' ? 'active' : ''}`} onClick={() => { setMode('banquet'); setSubmittedMsg(''); setError(''); }}>
              <CalendarDays size={14} /> Banquet &amp; Event Halls
            </button>
          </div>

          {submittedMsg ? (
            <div style={{ textAlign: 'center', padding: 24 }}>
              <CheckCircle2 size={40} style={{ color: 'var(--ok)', marginBottom: 10 }} />
              <h2 style={{ margin: '0 0 8px' }}>Confirmed!</h2>
              <p style={{ color: 'var(--ink-muted)', marginBottom: 16 }}>{submittedMsg}</p>
              <div style={{ display: 'flex', justifyContent: 'center', gap: 8, flexWrap: 'wrap' }}>
                {managePath && (
                  <a className="btn btn-primary" href={managePath}>
                    Manage / Confirm / Cancel Booking
                  </a>
                )}
                {icsPath && (
                  <a className="btn" href={icsPath}>
                    Add to Calendar (.ics)
                  </a>
                )}
                <button type="button" className="btn" onClick={() => { setSubmittedMsg(''); setSelSlot(null); setSelBanquet(null); }}>
                  Book Another
                </button>
              </div>
            </div>
          ) : mode === 'table' ? (
            <>
              {occupancy && (
                <div style={{ display: 'flex', alignItems: 'center', gap: 10, flexWrap: 'wrap', padding: '8px 12px', borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', fontSize: 12.5 }}>
                  <Users size={15} style={{ color: 'var(--brand)' }} />
                  <strong>Live dining room: {occupancy.guests_inside_now} / {occupancy.total_seats} guests seated now</strong>
                </div>
              )}

              <div style={{ display: 'grid', gridTemplateColumns: '1.3fr 1fr 130px', gap: 12 }}>
                <div>
                  <label className="field-label">Restaurant / Venue</label>
                  <select className="select" aria-label="Restaurant or venue" value={tableVenue} onChange={(e) => setTableVenue(e.target.value)}>
                    {tableVenues.map((v) => <option key={v} value={v}>{v}</option>)}
                  </select>
                </div>
                <div>
                  <label className="field-label">Date</label>
                  <input type="date" aria-label="Booking date" className="input num" value={date} onChange={(e) => setDate(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">Party Size</label>
                  <select className="select num" aria-label="Party size" value={partySize} onChange={(e) => setPartySize(e.target.value)}>
                    {[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 12].map((n) => (
                      <option key={n} value={String(n)}>{n} {n === 1 ? 'guest' : 'guests'}</option>
                    ))}
                  </select>
                </div>
              </div>

              {serviceGroups.map((svc) => (
                <div key={svc}>
                  <div style={{ fontSize: 12.5, fontWeight: 700, color: 'var(--ink-muted)', marginBottom: 8 }}>{svc}</div>
                  <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(140px, 1fr))', gap: 8 }}>
                    {slots.filter((s) => s.service_name === svc).map((s) => {
                      const isSel = selSlot?.start === s.start && selSlot.service_name === s.service_name;
                      return (
                        <button
                          key={`${s.service_name}-${s.start}`}
                          type="button"
                          aria-pressed={isSel}
                          disabled={!s.available && !s.waitlist_available}
                          onClick={() => {
                            setSelSlot(s);
                            setWaitlistMode(!s.available && s.waitlist_available);
                          }}
                          className="btn"
                          style={{
                            height: 'auto',
                            flexDirection: 'column',
                            alignItems: 'flex-start',
                            padding: '9px 11px',
                            textAlign: 'start',
                            opacity: s.available ? 1 : s.waitlist_available ? 0.8 : 0.4,
                            borderColor: isSel ? 'var(--brand)' : undefined,
                            background: isSel ? 'var(--brand-soft)' : undefined,
                          }}
                        >
                          <div className="num" style={{ fontWeight: 800, fontSize: 14, display: 'flex', alignItems: 'center', gap: 4 }}>
                            <Clock size={12} /> {s.start}
                          </div>
                          <div style={{ fontSize: 10.5, color: 'var(--ink-muted)', marginTop: 2 }}>
                            {s.available
                              ? s.assigned_table_label || `${s.turn_duration_mins}m table`
                              : s.waitlist_available
                                ? 'Full · Join Waitlist'
                                : formatSlotOutcome(s.outcome)}
                          </div>
                        </button>
                      );
                    })}
                  </div>
                </div>
              ))}

              {error && !selSlot && (
                <div role="alert" style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 10, padding: '10px 12px', borderRadius: 'var(--radius-sm)', background: 'var(--danger-soft)', color: 'var(--danger)', fontSize: 13 }}>
                  <span>{error}</span>
                  <button type="button" className="btn btn-sm" onClick={() => setReloadKey((k) => k + 1)}>Retry</button>
                </div>
              )}

              {selSlot && (
                <form onSubmit={(e) => void handleBookTable(e)} style={{ display: 'flex', flexDirection: 'column', gap: 12, padding: 14, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--brand)' }}>
                  <div style={{ fontWeight: 700, display: 'flex', justifyContent: 'space-between', flexWrap: 'wrap', gap: 6 }}>
                    <span>
                      {waitlistMode ? 'Join Priority Waitlist' : `Reserve ${selSlot.assigned_table_label}`} · {selSlot.date} ({selSlot.start}–{selSlot.end}) · {partySize}p
                    </span>
                    {selSlot.no_show_fee_minor > 0 && !waitlistMode && (
                      <span className="badge badge-warn">Free cancel up to 2h before · No-show €{(selSlot.no_show_fee_minor / 100).toFixed(0)}</span>
                    )}
                  </div>
                  {error && <div role="alert" className="badge badge-danger">{error}</div>}
                  <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(180px, 1fr))', gap: 10 }}>
                    <input className="input" required aria-label="Full Name *" placeholder="Full Name *" value={name} onChange={(e) => setName(e.target.value)} />
                    <input className="input" required type="email" aria-label="Email (for confirmation link) *" placeholder="Email (for confirmation link) *" value={email} onChange={(e) => setEmail(e.target.value)} />
                    <input className="input" aria-label="Phone / WhatsApp" placeholder="Phone / WhatsApp" value={phone} onChange={(e) => setPhone(e.target.value)} />
                  </div>
                  <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', alignItems: 'center' }}>
                    <span style={{ fontSize: 11.5, color: 'var(--ink-muted)', fontWeight: 600 }}>Dietary / Occasion:</span>
                    {DIETARY_CHIPS.map((tag) => (
                      <button
                        key={tag}
                        type="button"
                        aria-pressed={selectedTags.includes(tag)}
                        className={`btn btn-sm ${selectedTags.includes(tag) ? 'btn-primary' : ''}`}
                        onClick={() => toggleTag(tag)}
                      >
                        {tag}
                      </button>
                    ))}
                  </div>
                  <input className="input" aria-label="Special request (allergies, wheelchair, terrace preference…)" placeholder="Special request (allergies, wheelchair, terrace preference…)" value={notes} onChange={(e) => setNotes(e.target.value)} />
                  <label style={{ display: 'flex', alignItems: 'center', gap: 8, fontSize: 12, color: 'var(--ink-muted)' }}>
                    <input type="checkbox" checked={marketingOptIn} onChange={(e) => setMarketingOptIn(e.target.checked)} />
                    Optional (DSGVO Art. 7 / UWG): Send me seasonal menu offers &amp; invitations (opt out anytime).
                  </label>
                  <button type="submit" className="btn btn-primary btn-lg">
                    <Send size={15} /> {waitlistMode ? 'Join Waitlist Now' : 'Confirm Table Reservation'}
                  </button>
                </form>
              )}
            </>
          ) : (
            <>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 12 }}>
                <div>
                  <label className="field-label">Venue</label>
                  <select className="select" aria-label="Banquet venue" value={banquetVenue} onChange={(e) => setBanquetVenue(e.target.value)}>
                    {banquetVenues.map((v) => <option key={v} value={v}>{v}</option>)}
                  </select>
                </div>
                <div>
                  <label className="field-label">Event Date</label>
                  <input type="date" aria-label="Booking date" className="input num" value={date} onChange={(e) => setDate(e.target.value)} />
                </div>
              </div>
              <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(220px, 1fr))', gap: 10 }}>
                {banquetSlots.map((s, idx) => (
                  <button
                    key={idx}
                    type="button"
                    aria-pressed={selBanquet === s}
                    disabled={!s.available}
                    onClick={() => setSelBanquet(s)}
                    className="btn"
                    style={{
                      height: 'auto', flexDirection: 'column', alignItems: 'flex-start', padding: 12, textAlign: 'start',
                      opacity: s.available ? 1 : 0.45,
                      borderColor: selBanquet === s ? 'var(--brand)' : undefined,
                      background: selBanquet === s ? 'var(--brand-soft)' : undefined,
                    }}
                  >
                    <div style={{ fontWeight: 700, fontSize: 13.5 }}>{s.room_name}</div>
                    <div className="num" style={{ fontSize: 12, marginTop: 4 }}><Clock size={12} /> {s.start}–{s.end}</div>
                    <div style={{ display: 'flex', justifyContent: 'space-between', width: '100%', marginTop: 6, fontSize: 11.5 }}>
                      <span>{s.capacity_seated > 0 ? `${s.capacity_seated} seated` : `${s.capacity_standing ?? 80} standing`}</span>
                      <span className={`badge ${s.available ? 'badge-ok' : 'badge-danger'}`}>{s.available ? 'Frei' : 'Belegt'}</span>
                    </div>
                  </button>
                ))}
              </div>
              {error && !selBanquet && (
                <div role="alert" style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 10, padding: '10px 12px', borderRadius: 'var(--radius-sm)', background: 'var(--danger-soft)', color: 'var(--danger)', fontSize: 13 }}>
                  <span>{error}</span>
                  <button type="button" className="btn btn-sm" onClick={() => setReloadKey((k) => k + 1)}>Retry</button>
                </div>
              )}
              {selBanquet && (
                <form onSubmit={(e) => void handleBookBanquet(e)} style={{ display: 'flex', flexDirection: 'column', gap: 10, padding: 14, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--border)' }}>
                  <div style={{ fontWeight: 700 }}>Hall: {selBanquet.room_name} · {selBanquet.date} ({selBanquet.start}–{selBanquet.end})</div>
                  {error && <div role="alert" className="badge badge-danger">{error}</div>}
                  <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
                    <input className="input" required aria-label="Your Name" placeholder="Your Name" value={name} onChange={(e) => setName(e.target.value)} />
                    <input className="input" required type="email" aria-label="Email" placeholder="Email" value={email} onChange={(e) => setEmail(e.target.value)} />
                  </div>
                  <div style={{ display: 'grid', gridTemplateColumns: '1fr 140px', gap: 10 }}>
                    <input className="input" aria-label="Phone / WhatsApp" placeholder="Phone / WhatsApp" value={phone} onChange={(e) => setPhone(e.target.value)} />
                    <input className="input num" type="number" min={2} value={guests} onChange={(e) => setGuests(e.target.value)} aria-label="Guests" placeholder="Guests" />
                  </div>
                  <label style={{ display: 'flex', alignItems: 'center', gap: 8, fontSize: 12, color: 'var(--ink-muted)' }}>
                    <input type="checkbox" checked={marketingOptIn} onChange={(e) => setMarketingOptIn(e.target.checked)} />
                    Optional (DSGVO Art. 7): Also email me seasonal banquet offers.
                  </label>
                  <button type="submit" className="btn btn-primary btn-lg"><Send size={15} /> Request Banquet Slot</button>
                </form>
              )}
            </>
          )}
        </div>
      </div>
      <PublicLegalFooter />
    </main>
  );
}
