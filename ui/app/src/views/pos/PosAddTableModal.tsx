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

export function PosAddTableModal({ open, defaultVenue, onClose, onRefresh, onNotify }: Props) {
  const [venueName, setVenueName] = useState(defaultVenue);
  useEffect(() => {
    setVenueName(defaultVenue);
  }, [defaultVenue]);
  const [floorName, setFloorName] = useState('Main Floor');
  const [tableCode, setTableCode] = useState('');
  const [seats, setSeats] = useState('4');
  const [saving, setSaving] = useState(false);
  useEscapeKey(open, onClose);

  if (!open) return null;

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setSaving(true);
    try {
      await postJson('/api/v3/pos/tables', {
        venue_name: venueName.trim() || defaultVenue,
        floor_name: floorName.trim() || 'Main Floor',
        table_code: tableCode.trim().toUpperCase(),
        seats: Number.parseInt(seats, 10) || 4,
      });
      onNotify(`Added table ${tableCode.trim().toUpperCase()}`);
      setTableCode('');
      onClose();
      await onRefresh();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="Add POS table">
      <button type="button" className="modal-scrim" aria-label="Close dialog" onClick={onClose} tabIndex={-1} />
      <div className="modal-card" style={{ maxWidth: 420 }}>
        <div className="card-head">
          <h3 className="card-title">Add Floor Table</h3>
          <button type="button" className="btn btn-sm" onClick={onClose}>Close</button>
        </div>
        <form onSubmit={(e) => void submit(e)} className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          <label style={{ display: 'block' }}><span className="field-label">Venue</span><input className="input" required value={venueName} onChange={(e) => setVenueName(e.target.value)} /></label>
          <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8 }}>
            <label style={{ display: 'block' }}><span className="field-label">Floor / Area</span><input className="input" required value={floorName} onChange={(e) => setFloorName(e.target.value)} /></label>
            <label style={{ display: 'block' }}><span className="field-label">Table Code</span><input className="input mono" required placeholder="e.g. T12" value={tableCode} onChange={(e) => setTableCode(e.target.value)} /></label>
          </div>
          <label style={{ display: 'block' }}><span className="field-label">Seats</span><input className="input num" type="number" min={1} max={60} value={seats} onChange={(e) => setSeats(e.target.value)} /></label>
          <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
            <button type="button" className="btn" onClick={onClose}>Cancel</button>
            <button type="submit" className="btn btn-primary" disabled={saving}>{saving ? 'Saving…' : 'Save Table'}</button>
          </div>
        </form>
      </div>
    </div>
  );
}
