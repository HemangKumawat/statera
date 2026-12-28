import { useEffect, useState } from 'react';
import { postJson } from '../../api';
import { useEscapeKey } from '../../hooks/useEscapeKey';

interface Props {
  open: boolean;
  defaultVenue: string;
  onClose: () => void;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function AddRoomModal({ open, defaultVenue, onClose, onRefresh, onNotify }: Props) {
  const [venueName, setVenueName] = useState(defaultVenue);
  const [roomName, setRoomName] = useState('');
  const [areaSqm, setAreaSqm] = useState('');
  const [capSeated, setCapSeated] = useState('60');
  const [capStanding, setCapStanding] = useState('100');
  const [capBankett, setCapBankett] = useState('');
  const [capParlament, setCapParlament] = useState('');
  const [capUForm, setCapUForm] = useState('');
  const [capTheater, setCapTheater] = useState('');
  const [capStehempfang, setCapStehempfang] = useState('');
  const [blocksRooms, setBlocksRooms] = useState('');
  const [notes, setNotes] = useState('');
  const [saving, setSaving] = useState(false);

  useEscapeKey(open, onClose);

  useEffect(() => {
    if (open) setVenueName(defaultVenue);
  }, [open, defaultVenue]);

  if (!open) return null;

  const parsePosInt = (raw: string): number => {
    const n = Number.parseInt(raw, 10);
    return Number.isFinite(n) && n > 0 ? n : 0;
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const cleanRoom = roomName.trim();
    const cleanVenue = venueName.trim() || defaultVenue;
    if (!cleanRoom) return;
    setSaving(true);
    try {
      const capMatrix: Record<string, number> = {};
      const entries: Array<[string, string]> = [
        ['bankett', capBankett],
        ['parlament', capParlament],
        ['u_form', capUForm],
        ['theater', capTheater],
        ['stehempfang', capStehempfang],
      ];
      for (const [key, raw] of entries) {
        const val = parsePosInt(raw);
        if (val > 0) capMatrix[key] = val;
      }
      const blocked = blocksRooms
        .split(',')
        .map((s) => s.trim())
        .filter(Boolean);
      const areaVal = Number.parseFloat(areaSqm.replace(',', '.'));
      const spec = {
        venue_name: cleanVenue,
        room_name: cleanRoom,
        capacity_seated: parsePosInt(capSeated) || 40,
        capacity_standing: parsePosInt(capStanding),
        area_sqm: Number.isFinite(areaVal) && areaVal > 0 ? areaVal : 0,
        capacity_by_seating: capMatrix,
        blocks_rooms: blocked,
        notes: notes.trim(),
      };
      await postJson('/api/v3/venues/spaces/bulk', { spaces: [spec] });
      setRoomName('');
      setAreaSqm('');
      setCapBankett('');
      setCapParlament('');
      setCapUForm('');
      setCapTheater('');
      setCapStehempfang('');
      setBlocksRooms('');
      setNotes('');
      onClose();
      onNotify(`Saved room '${cleanRoom}' (${cleanVenue})`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="Add room or hall">
      <button type="button" className="modal-scrim" aria-label="Close dialog" onClick={onClose} tabIndex={-1} />
      <div className="modal-card" style={{ maxWidth: 520 }}>
        <div className="card-head">
          <h3 className="card-title">Add Room / Hall</h3>
          <button type="button" className="btn btn-sm" onClick={onClose}>Close</button>
        </div>
        <form
          onSubmit={(e) => void handleSubmit(e)}
          className="card-pad"
          style={{ display: 'flex', flexDirection: 'column', gap: 10 }}
        >
          <div className="form-grid-2">
            <label style={{ display: 'block' }}>
              <span className="field-label">Location / Venue Name</span>
              <input className="input" aria-label="Location or venue name" required value={venueName} onChange={(e) => setVenueName(e.target.value)} />
            </label>
            <label style={{ display: 'block' }}>
              <span className="field-label">Room / Hall Name</span>
              <input className="input" aria-label="Room or hall name" required placeholder="e.g. Main Hall" value={roomName} onChange={(e) => setRoomName(e.target.value)} />
            </label>
          </div>
          <div className="form-grid-3">
            <label style={{ display: 'block' }}>
              <span className="field-label">Fläche (m²)</span>
              <input className="input num" aria-label="Area in square meters" type="number" step="0.5" min={0} placeholder="120" value={areaSqm} onChange={(e) => setAreaSqm(e.target.value)} />
            </label>
            <label style={{ display: 'block' }}>
              <span className="field-label">Seated Capacity</span>
              <input className="input num" aria-label="Seated guest capacity" type="number" min={0} value={capSeated} onChange={(e) => setCapSeated(e.target.value)} />
            </label>
            <label style={{ display: 'block' }}>
              <span className="field-label">Standing Capacity</span>
              <input className="input num" aria-label="Standing guest capacity" type="number" min={0} value={capStanding} onChange={(e) => setCapStanding(e.target.value)} />
            </label>
          </div>
          <div style={{ padding: 10, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', display: 'flex', flexDirection: 'column', gap: 8 }}>
            <div style={{ fontSize: 12, fontWeight: 700, color: 'var(--ink-secondary)' }}>
              Kapazität nach Bestuhlung (optional)
            </div>
            <div className="form-grid-3">
              <label style={{ display: 'block' }}>
                <span className="field-label">Bankett</span>
                <input className="input num" aria-label="Bankett capacity" type="number" min={0} placeholder="80" value={capBankett} onChange={(e) => setCapBankett(e.target.value)} />
              </label>
              <label style={{ display: 'block' }}>
                <span className="field-label">Parlament</span>
                <input className="input num" aria-label="Parlament capacity" type="number" min={0} placeholder="60" value={capParlament} onChange={(e) => setCapParlament(e.target.value)} />
              </label>
              <label style={{ display: 'block' }}>
                <span className="field-label">U-Form</span>
                <input className="input num" aria-label="U-Form capacity" type="number" min={0} placeholder="40" value={capUForm} onChange={(e) => setCapUForm(e.target.value)} />
              </label>
            </div>
            <div className="form-grid-2">
              <label style={{ display: 'block' }}>
                <span className="field-label">Theater</span>
                <input className="input num" aria-label="Theater capacity" type="number" min={0} placeholder="120" value={capTheater} onChange={(e) => setCapTheater(e.target.value)} />
              </label>
              <label style={{ display: 'block' }}>
                <span className="field-label">Stehempfang</span>
                <input className="input num" aria-label="Stehempfang capacity" type="number" min={0} placeholder="150" value={capStehempfang} onChange={(e) => setCapStehempfang(e.target.value)} />
              </label>
            </div>
          </div>
          <label style={{ display: 'block' }}>
            <span className="field-label">Blockiert Kombi-Räume (kommagetrennt, optional)</span>
            <input className="input" aria-label="Blocks combo rooms comma-separated" placeholder="z. B. Saal Nord, Terrasse" value={blocksRooms} onChange={(e) => setBlocksRooms(e.target.value)} />
          </label>
          <label style={{ display: 'block' }}>
            <span className="field-label">Notes (optional)</span>
            <input className="input" aria-label="Room notes" placeholder="Beamer, Bühne, direkter Terrassenzugang…" value={notes} onChange={(e) => setNotes(e.target.value)} />
          </label>
          <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
            <button type="button" className="btn" onClick={onClose}>Cancel</button>
            <button type="submit" className="btn btn-primary" disabled={saving}>
              {saving ? 'Saving…' : 'Save Room'}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
