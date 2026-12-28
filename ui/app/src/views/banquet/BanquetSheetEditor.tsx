import { useEffect, useState } from 'react';
import { Plus, Save, Trash2 } from 'lucide-react';
import type { BanquetBooking } from '../../types';
import { parseEurToMinor, postJson } from '../../api';
import { SEATING_STYLES } from './banquetHelpers';

interface RunOfShowItem {
  time: string;
  label: string;
  notes: string;
}

interface MenuCourseItem {
  name: string;
  portions: number;
}

interface AvItem {
  item: string;
  qty: number;
  notes: string;
}

interface Props {
  booking: BanquetBooking;
  canEdit: boolean;
  onUpdated: (b: BanquetBooking) => void;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

function safeJsonParse<T>(raw: string | undefined, fallback: T): T {
  if (!raw) return fallback;
  try {
    return JSON.parse(raw) as T;
  } catch {
    return fallback;
  }
}

export function BanquetSheetEditor({ booking, canEdit, onUpdated, onRefresh, onNotify }: Props) {
  const [vaNumber, setVaNumber] = useState(booking.va_number ?? '');
  const [seatingStyle, setSeatingStyle] = useState(booking.seating_style ?? '');
  const [portalSource, setPortalSource] = useState(booking.lead_portal_source ?? '');
  const [depositPct, setDepositPct] = useState(String((booking.deposit_pct_bps ?? 1500) / 100));
  const [depositEur, setDepositEur] = useState(booking.deposit_minor ? (booking.deposit_minor / 100).toFixed(2) : '');
  const [depositDue, setDepositDue] = useState(booking.deposit_due_date ?? '');
  const [depositPaid, setDepositPaid] = useState(booking.deposit_paid_at ?? '');
  const [depositMethod, setDepositMethod] = useState(booking.deposit_payment_method || 'Überweisung');
  const [cancelUntil, setCancelUntil] = useState(booking.cancel_free_until ?? '');
  const [headcountDl, setHeadcountDl] = useState(booking.headcount_deadline ?? '');

  const [runOfShow, setRunOfShow] = useState<RunOfShowItem[]>([]);
  const [courses, setCourses] = useState<MenuCourseItem[]>([]);
  const [vegan, setVegan] = useState('0');
  const [vegetarian, setVegetarian] = useState('0');
  const [halal, setHalal] = useState('0');
  const [glutenFree, setGlutenFree] = useState('0');
  const [allergensNote, setAllergensNote] = useState('');
  const [avItems, setAvItems] = useState<AvItem[]>([]);
  const [vendors, setVendors] = useState('');
  const [logisticsNotes, setLogisticsNotes] = useState('');
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    setVaNumber(booking.va_number ?? '');
    setSeatingStyle(booking.seating_style ?? '');
    setPortalSource(booking.lead_portal_source ?? '');
    setDepositPct(String((booking.deposit_pct_bps ?? 1500) / 100));
    setDepositEur(booking.deposit_minor ? (booking.deposit_minor / 100).toFixed(2) : '');
    setDepositDue(booking.deposit_due_date ?? '');
    setDepositPaid(booking.deposit_paid_at ?? '');
    setDepositMethod(booking.deposit_payment_method || 'Überweisung');
    setCancelUntil(booking.cancel_free_until ?? '');
    setHeadcountDl(booking.headcount_deadline ?? '');

    const rosRaw = safeJsonParse<unknown[]>(booking.run_of_show_json, []);
    setRunOfShow(
      Array.isArray(rosRaw)
        ? rosRaw.map((x) => {
            const obj = (x && typeof x === 'object' ? x : {}) as Record<string, unknown>;
            return {
              time: String(obj.time ?? ''),
              label: String(obj.label ?? obj.title ?? ''),
              notes: String(obj.notes ?? ''),
            };
          })
        : []
    );

    const menuRaw = safeJsonParse<Record<string, unknown>>(booking.menu_spec_json, {});
    const rawCourses = Array.isArray(menuRaw.courses) ? menuRaw.courses : [];
    setCourses(
      rawCourses.map((c) => {
        if (typeof c === 'string') return { name: c, portions: booking.guests || 1 };
        const obj = (c && typeof c === 'object' ? c : {}) as Record<string, unknown>;
        return { name: String(obj.name ?? ''), portions: Number(obj.portions ?? booking.guests) || 1 };
      })
    );
    const diet = (menuRaw.dietary && typeof menuRaw.dietary === 'object' ? menuRaw.dietary : {}) as Record<string, unknown>;
    setVegan(String(Number(diet.vegan ?? 0) || 0));
    setVegetarian(String(Number(diet.vegetarian ?? 0) || 0));
    setHalal(String(Number(diet.halal ?? 0) || 0));
    setGlutenFree(String(Number(diet.gluten_free ?? 0) || 0));
    setAllergensNote(String(diet.allergens_note ?? ''));

    const avRaw = safeJsonParse<unknown[]>(booking.av_equipment_json, []);
    setAvItems(
      Array.isArray(avRaw)
        ? avRaw.map((x) => {
            if (typeof x === 'string') return { item: x, qty: 1, notes: '' };
            const obj = (x && typeof x === 'object' ? x : {}) as Record<string, unknown>;
            return { item: String(obj.item ?? obj.name ?? ''), qty: Number(obj.qty ?? 1) || 1, notes: String(obj.notes ?? '') };
          })
        : []
    );

    const logRaw = safeJsonParse<Record<string, unknown>>(booking.logistics_json, {});
    setVendors(String(logRaw.external_vendors ?? ''));
    setLogisticsNotes(String(logRaw.setup_notes ?? ''));
    // Reset function-sheet draft only when switching bookings.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [booking.id]);

  const handleSave = async (e: React.FormEvent) => {
    e.preventDefault();
    setSaving(true);
    try {
      const pctNum = Number.parseFloat(depositPct.replace(',', '.'));
      const pctBps = Number.isFinite(pctNum) && pctNum >= 0 ? Math.min(10_000, Math.round(pctNum * 100)) : 1500;
      const menuSpec = {
        courses: courses.filter((c) => c.name.trim()),
        dietary: {
          vegan: Number.parseInt(vegan, 10) || 0,
          vegetarian: Number.parseInt(vegetarian, 10) || 0,
          halal: Number.parseInt(halal, 10) || 0,
          gluten_free: Number.parseInt(glutenFree, 10) || 0,
          allergens_note: allergensNote.trim(),
        },
      };
      const logistics = {
        external_vendors: vendors.trim(),
        setup_notes: logisticsNotes.trim(),
      };
      const res = await postJson<{ booking?: BanquetBooking }>(`/api/v3/banquet/bookings/${booking.id}/extended`, {
        va_number: vaNumber.trim(),
        seating_style: seatingStyle,
        lead_portal_source: portalSource.trim(),
        deposit_pct_bps: pctBps,
        deposit_minor: depositEur.trim() ? parseEurToMinor(depositEur) : 0,
        deposit_due_date: depositDue,
        deposit_paid_at: depositPaid,
        deposit_payment_method: depositMethod,
        cancel_free_until: cancelUntil,
        headcount_deadline: headcountDl,
        run_of_show_json: JSON.stringify(runOfShow.filter((r) => r.time.trim() || r.label.trim())),
        menu_spec_json: JSON.stringify(menuSpec),
        av_equipment_json: JSON.stringify(avItems.filter((a) => a.item.trim())),
        logistics_json: JSON.stringify(logistics),
      });
      if (res.booking) onUpdated(res.booking);
      onNotify('Function-Sheet (BEO) & Fristen gespeichert');
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setSaving(false);
    }
  };

  return (
    <form onSubmit={(e) => void handleSave(e)} style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
      <div className="form-grid-3">
        <div>
          <label className="field-label">VA-Nummer</label>
          <input className="input mono" aria-label="VA number" disabled={!canEdit} placeholder="VA-2026-001" value={vaNumber} onChange={(e) => setVaNumber(e.target.value)} />
        </div>
        <div>
          <label className="field-label">Bestuhlung</label>
          <select className="select" aria-label="Function sheet seating style" disabled={!canEdit} value={seatingStyle} onChange={(e) => setSeatingStyle(e.target.value)}>
            <option value="">Standard</option>
            {SEATING_STYLES.map((s) => <option key={s.key} value={s.key}>{s.label}</option>)}
          </select>
        </div>
        <div>
          <label className="field-label">Lead-Portal Quelle</label>
          <input className="input" aria-label="Lead portal source" disabled={!canEdit} placeholder="z. B. Direkt, Event-Portal" value={portalSource} onChange={(e) => setPortalSource(e.target.value)} />
        </div>
      </div>

      <div className="form-grid-4">
        <div>
          <label className="field-label">Anzahlung %</label>
          <input className="input num" aria-label="Deposit percentage" disabled={!canEdit} type="number" min={0} max={100} step="1" value={depositPct} onChange={(e) => setDepositPct(e.target.value)} />
        </div>
        <div>
          <label className="field-label">Anzahlung (€)</label>
          <input className="input num" aria-label="Deposit amount EUR" disabled={!canEdit} placeholder="750.00" value={depositEur} onChange={(e) => setDepositEur(e.target.value)} />
        </div>
        <div>
          <label className="field-label">Fällig am</label>
          <input className="input num" aria-label="Deposit due date" disabled={!canEdit} type="date" value={depositDue} onChange={(e) => setDepositDue(e.target.value)} />
        </div>
        <div>
          <label className="field-label">Zahlart</label>
          <select className="select" aria-label="Deposit payment method" disabled={!canEdit} value={depositMethod} onChange={(e) => setDepositMethod(e.target.value)}>
            <option value="Überweisung">Überweisung</option>
            <option value="bar">Bar</option>
          </select>
        </div>
      </div>

      <div className="form-grid-3">
        <div>
          <label className="field-label">Anzahlung bezahlt am</label>
          <input className="input num" aria-label="Deposit paid date" disabled={!canEdit} type="date" value={depositPaid} onChange={(e) => setDepositPaid(e.target.value)} />
        </div>
        <div>
          <label className="field-label">Stornofrist kostenfrei bis</label>
          <input className="input num" aria-label="Free cancellation deadline" disabled={!canEdit} type="date" value={cancelUntil} onChange={(e) => setCancelUntil(e.target.value)} />
        </div>
        <div>
          <label className="field-label">Meldefrist Personen</label>
          <input className="input num" aria-label="Headcount deadline" disabled={!canEdit} type="date" value={headcountDl} onChange={(e) => setHeadcountDl(e.target.value)} />
        </div>
      </div>

      <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
          <span className="field-label" style={{ margin: 0 }}>Ablaufplan (Run of Show)</span>
          {canEdit && (
            <button type="button" className="btn btn-sm" onClick={() => setRunOfShow((cur) => [...cur, { time: '14:00', label: '', notes: '' }])}>
              <Plus size={12} /> Schritt
            </button>
          )}
        </div>
        {runOfShow.map((row, idx) => (
          <div key={idx} style={{ display: 'grid', gridTemplateColumns: '84px 1fr 1fr auto', gap: 6 }}>
            <input className="input num" aria-label={`Run of show time ${idx + 1}`} disabled={!canEdit} placeholder="14:00" value={row.time} onChange={(e) => setRunOfShow((cur) => cur.map((r, i) => (i === idx ? { ...r, time: e.target.value } : r)))} />
            <input className="input" aria-label={`Run of show label ${idx + 1}`} disabled={!canEdit} placeholder="Sektempfang" value={row.label} onChange={(e) => setRunOfShow((cur) => cur.map((r, i) => (i === idx ? { ...r, label: e.target.value } : r)))} />
            <input className="input" aria-label={`Run of show notes ${idx + 1}`} disabled={!canEdit} placeholder="Hinweise" value={row.notes} onChange={(e) => setRunOfShow((cur) => cur.map((r, i) => (i === idx ? { ...r, notes: e.target.value } : r)))} />
            {canEdit && (
              <button type="button" className="btn btn-sm" aria-label={`Remove run of show step ${idx + 1}`} onClick={() => setRunOfShow((cur) => cur.filter((_, i) => i !== idx))}>
                <Trash2 size={12} />
              </button>
            )}
          </div>
        ))}
      </div>

      <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
          <span className="field-label" style={{ margin: 0 }}>Menü-Gänge &amp; Ernährungszahlen</span>
          {canEdit && (
            <button type="button" className="btn btn-sm" onClick={() => setCourses((cur) => [...cur, { name: '', portions: booking.guests || 1 }])}>
              <Plus size={12} /> Gang
            </button>
          )}
        </div>
        {courses.map((c, idx) => (
          <div key={idx} style={{ display: 'grid', gridTemplateColumns: '1fr 84px auto', gap: 6 }}>
            <input className="input" aria-label={`Menu course ${idx + 1}`} disabled={!canEdit} placeholder="z. B. Kürbiscremesuppe / Hauptgang" value={c.name} onChange={(e) => setCourses((cur) => cur.map((r, i) => (i === idx ? { ...r, name: e.target.value } : r)))} />
            <input className="input num" type="number" min={1} aria-label={`Course portions ${idx + 1}`} disabled={!canEdit} value={c.portions} onChange={(e) => setCourses((cur) => cur.map((r, i) => (i === idx ? { ...r, portions: Number.parseInt(e.target.value, 10) || 1 } : r)))} />
            {canEdit && (
              <button type="button" className="btn btn-sm" aria-label={`Remove course ${idx + 1}`} onClick={() => setCourses((cur) => cur.filter((_, i) => i !== idx))}>
                <Trash2 size={12} />
              </button>
            )}
          </div>
        ))}
        <div className="form-grid-4">
          <div><label className="field-label">Vegan</label><input className="input num" type="number" min={0} aria-label="Vegan guest count" disabled={!canEdit} value={vegan} onChange={(e) => setVegan(e.target.value)} /></div>
          <div><label className="field-label">Vegetarisch</label><input className="input num" type="number" min={0} aria-label="Vegetarian guest count" disabled={!canEdit} value={vegetarian} onChange={(e) => setVegetarian(e.target.value)} /></div>
          <div><label className="field-label">Halal</label><input className="input num" type="number" min={0} aria-label="Halal guest count" disabled={!canEdit} value={halal} onChange={(e) => setHalal(e.target.value)} /></div>
          <div><label className="field-label">Glutenfrei</label><input className="input num" type="number" min={0} aria-label="Gluten-free guest count" disabled={!canEdit} value={glutenFree} onChange={(e) => setGlutenFree(e.target.value)} /></div>
        </div>
        <input className="input" aria-label="Allergen and kitchen notes" disabled={!canEdit} placeholder="Allergene / Sonderwünsche (z. B. 2x Nussallergie, Kinderstühle)…" value={allergensNote} onChange={(e) => setAllergensNote(e.target.value)} />
      </div>

      <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
          <span className="field-label" style={{ margin: 0 }}>Technik / AV-Ausstattung</span>
          {canEdit && (
            <button type="button" className="btn btn-sm" onClick={() => setAvItems((cur) => [...cur, { item: '', qty: 1, notes: '' }])}>
              <Plus size={12} /> AV-Posten
            </button>
          )}
        </div>
        {avItems.map((av, idx) => (
          <div key={idx} style={{ display: 'grid', gridTemplateColumns: '1fr 64px 1fr auto', gap: 6 }}>
            <input className="input" aria-label={`AV item ${idx + 1}`} disabled={!canEdit} placeholder="Beamer / Funkmikro / DJ-Pult" value={av.item} onChange={(e) => setAvItems((cur) => cur.map((r, i) => (i === idx ? { ...r, item: e.target.value } : r)))} />
            <input className="input num" type="number" min={1} aria-label={`AV quantity ${idx + 1}`} disabled={!canEdit} value={av.qty} onChange={(e) => setAvItems((cur) => cur.map((r, i) => (i === idx ? { ...r, qty: Number.parseInt(e.target.value, 10) || 1 } : r)))} />
            <input className="input" aria-label={`AV notes ${idx + 1}`} disabled={!canEdit} placeholder="Hinweise" value={av.notes} onChange={(e) => setAvItems((cur) => cur.map((r, i) => (i === idx ? { ...r, notes: e.target.value } : r)))} />
            {canEdit && (
              <button type="button" className="btn btn-sm" aria-label={`Remove AV item ${idx + 1}`} onClick={() => setAvItems((cur) => cur.filter((_, i) => i !== idx))}>
                <Trash2 size={12} />
              </button>
            )}
          </div>
        ))}
      </div>

      <div className="form-grid-2">
        <div>
          <label className="field-label">Externe Dienstleister (DJ, Florist, Foto)</label>
          <input className="input" aria-label="External vendors" disabled={!canEdit} placeholder="Floristik Müller (Anlieferung 11:00)…" value={vendors} onChange={(e) => setVendors(e.target.value)} />
        </div>
        <div>
          <label className="field-label">Logistik &amp; Aufbau-Hinweise</label>
          <input className="input" aria-label="Logistics and setup notes" disabled={!canEdit} placeholder="Laderampe Nord, Kühlwagen…" value={logisticsNotes} onChange={(e) => setLogisticsNotes(e.target.value)} />
        </div>
      </div>

      {canEdit && (
        <div style={{ display: 'flex', justifyContent: 'flex-end' }}>
          <button type="submit" className="btn btn-primary btn-sm" disabled={saving}>
            <Save size={13} /> {saving ? 'Speichert…' : 'Function-Sheet & Fristen speichern'}
          </button>
        </div>
      )}
    </form>
  );
}
