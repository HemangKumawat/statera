import { useState } from 'react';
import type { BootstrapPayload } from '../../types';
import { parseEurToMinor, postJson } from '../../api';

export const PIPELINE_STAGES = [
  { key: 'Anfrage', label: 'Anfrage', prob: 15 },
  { key: 'Qualifiziert', label: 'Qualifiziert', prob: 30 },
  { key: 'Besichtigung', label: 'Besichtigung', prob: 50 },
  { key: 'Angebot', label: 'Angebot', prob: 65 },
  { key: 'Option', label: 'Option', prob: 85 },
  { key: 'Gewonnen', label: 'Gewonnen', prob: 100 },
];

interface Props {
  open: boolean;
  data: BootstrapPayload;
  onClose: () => void;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function NewDealModal({ open, data, onClose, onRefresh, onNotify }: Props) {
  const [newContactId, setNewContactId] = useState<number>(data.contacts[0]?.id ?? 1);
  const [newTitle, setNewTitle] = useState('');
  const [newStage, setNewStage] = useState('Anfrage');
  const [newVal, setNewVal] = useState('4500.00');

  if (!open) return null;

  const handleCreate = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!newTitle.trim()) return;
    try {
      await postJson('/api/v2/opportunities', {
        contact_id: newContactId,
        pipeline_name: 'Events & Banquets',
        stage_name: newStage,
        title: newTitle.trim(),
        monetary_value_minor: parseEurToMinor(newVal),
      });
      setNewTitle('');
      onClose();
      onNotify(`Deal '${newTitle.trim()}' created in ${newStage}`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  return (
    <div className="modal-backdrop" role="dialog" aria-modal="true">
      <button type="button" className="modal-scrim" aria-label="Close dialog" onClick={onClose} tabIndex={-1} />
      <div className="modal-card">
        <div className="card-head">
          <h3 className="card-title">Create Pipeline Opportunity</h3>
          <button className="btn btn-sm" onClick={onClose}>Close</button>
        </div>
        <form onSubmit={handleCreate} className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          <div>
            <label className="field-label">Deal title</label>
            <input
              className="input"
              required
              aria-label="e.g. Sommerfest Spree Robotics (140p)" placeholder="e.g. Sommerfest Spree Robotics (140p)"
              value={newTitle}
              onChange={(e) => setNewTitle(e.target.value)}
            />
          </div>
          <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 12 }}>
            <div>
              <label className="field-label">Guest / Contact</label>
              <select className="select" value={newContactId} onChange={(e) => setNewContactId(Number(e.target.value))}>
                {data.contacts.map((c) => (
                  <option key={c.id} value={c.id}>{c.name}</option>
                ))}
              </select>
            </div>
            <div>
              <label className="field-label">Stage</label>
              <select className="select" value={newStage} onChange={(e) => setNewStage(e.target.value)}>
                {PIPELINE_STAGES.map((s) => (
                  <option key={s.key} value={s.key}>{s.label}</option>
                ))}
              </select>
            </div>
          </div>
          <div>
            <label className="field-label">Expected value (EUR)</label>
            <input className="input num" value={newVal} onChange={(e) => setNewVal(e.target.value)} />
          </div>
          <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8, marginTop: 8 }}>
            <button type="button" className="btn" onClick={onClose}>Cancel</button>
            <button type="submit" className="btn btn-primary">Create Deal</button>
          </div>
        </form>
      </div>
    </div>
  );
}
