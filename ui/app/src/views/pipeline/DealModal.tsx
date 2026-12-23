import { useEffect, useMemo, useState } from 'react';
import type { BootstrapPayload } from '../../types';
import { parseEurToMinor, postJson } from '../../api';
import { useEscapeKey } from '../../hooks/useEscapeKey';

export const PIPELINE_STAGES = [
  { key: 'Anfrage', label: 'Anfrage', prob: 15 },
  { key: 'Qualifiziert', label: 'Qualifiziert', prob: 30 },
  { key: 'Besichtigung', label: 'Besichtigung', prob: 50 },
  { key: 'Angebot', label: 'Angebot', prob: 65 },
  { key: 'Option', label: 'Option', prob: 85 },
  { key: 'Gewonnen', label: 'Gewonnen', prob: 100 },
];

export function pipelineStagesForProfile(profile?: string | null, isHospitality = false) {
  const p = (profile ?? '').toLowerCase();
  if (isHospitality || p.startsWith('hospitality') || p.includes('dining') || p.includes('kitchen')) {
    return PIPELINE_STAGES;
  }
  if (p.includes('ngo') || p.includes('community')) {
    return [
      { key: 'Prospect', label: 'Prospect', prob: 15 },
      { key: 'Grant Draft', label: 'Grant Draft', prob: 35 },
      { key: 'Submitted', label: 'Submitted', prob: 55 },
      { key: 'Under Review', label: 'Under Review', prob: 75 },
      { key: 'Approved', label: 'Approved', prob: 90 },
      { key: 'Gewonnen', label: 'Awarded', prob: 100 },
    ];
  }
  if (p.includes('university')) {
    return [
      { key: 'Concept', label: 'Concept', prob: 15 },
      { key: 'Proposal Draft', label: 'Proposal Draft', prob: 35 },
      { key: 'Submitted', label: 'Submitted', prob: 55 },
      { key: 'Peer Review', label: 'Peer Review', prob: 75 },
      { key: 'Approved', label: 'Approved', prob: 90 },
      { key: 'Gewonnen', label: 'Funded', prob: 100 },
    ];
  }
  return [
    { key: 'New', label: 'New', prob: 15 },
    { key: 'Qualified', label: 'Qualified', prob: 30 },
    { key: 'Discovery', label: 'Discovery', prob: 50 },
    { key: 'Proposal', label: 'Proposal', prob: 65 },
    { key: 'Negotiation', label: 'Negotiation', prob: 85 },
    { key: 'Gewonnen', label: 'Won', prob: 100 },
  ];
}

interface Props {
  open: boolean;
  data: BootstrapPayload;
  onClose: () => void;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function NewDealModal({ open, data, onClose, onRefresh, onNotify }: Props) {
  const isHospitality = Boolean(
    data.modules?.allowed_routes?.includes('banquet') || data.modules?.allowed_routes?.includes('pos')
  );
  const stages = useMemo(
    () => pipelineStagesForProfile(data.modules?.active_profile, isHospitality),
    [data.modules?.active_profile, isHospitality]
  );
  const pipelineLabel = data.modules?.route_labels?.pipeline ?? (isHospitality ? 'Events & Banquets' : 'Pipeline');
  const [newContactId, setNewContactId] = useState<number>(data.contacts[0]?.id ?? 0);
  const [newTitle, setNewTitle] = useState('');
  const [newStage, setNewStage] = useState(stages[0]?.key ?? 'New');
  const [newVal, setNewVal] = useState('');
  useEscapeKey(open, onClose);

  useEffect(() => {
    setNewStage(stages[0]?.key ?? 'New');
  }, [stages]);
  useEffect(() => {
    if (data.contacts.length > 0 && !data.contacts.some((c) => c.id === newContactId)) {
      setNewContactId(data.contacts[0].id);
    }
  }, [data.contacts, newContactId]);

  if (!open) return null;

  const handleCreate = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!newTitle.trim()) return;
    try {
      await postJson('/api/v2/opportunities', {
        contact_id: newContactId,
        pipeline_name: pipelineLabel,
        stage_name: newStage,
        title: newTitle.trim(),
        monetary_value_minor: parseEurToMinor(newVal),
      });
      setNewTitle('');
      setNewVal('');
      onClose();
      onNotify(`Entry '${newTitle.trim()}' created in ${newStage}`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  return (
    <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label={`Create ${pipelineLabel} Entry`}>
      <button type="button" className="modal-scrim" aria-label="Close dialog" onClick={onClose} tabIndex={-1} />
      <div className="modal-card">
        <div className="card-head">
          <h3 className="card-title">Create {pipelineLabel} Entry</h3>
          <button type="button" className="btn btn-sm" onClick={onClose}>Close</button>
        </div>
        <form onSubmit={handleCreate} className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          <div>
            <label className="field-label">Title</label>
            <input
              className="input"
              required
              aria-label="Opportunity title"
              placeholder={isHospitality ? 'e.g. Summer Reception (140 guests)' : 'e.g. Q3 Partnership / Grant Proposal'}
              value={newTitle}
              onChange={(e) => setNewTitle(e.target.value)}
            />
          </div>
          <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 12 }}>
            <div>
              <label className="field-label">{isHospitality ? 'Guest / Contact' : 'Contact'}</label>
              <select className="select" aria-label={isHospitality ? 'Guest or contact' : 'Contact'} value={newContactId} onChange={(e) => setNewContactId(Number(e.target.value))}>
                {data.contacts.map((c) => (
                  <option key={c.id} value={c.id}>{c.name}</option>
                ))}
              </select>
            </div>
            <div>
              <label className="field-label">Stage</label>
              <select className="select" aria-label="Pipeline stage" value={newStage} onChange={(e) => setNewStage(e.target.value)}>
                {stages.map((s) => (
                  <option key={s.key} value={s.key}>{s.label}</option>
                ))}
              </select>
            </div>
          </div>
          <div>
            <label className="field-label">Expected value (EUR)</label>
            <input className="input num" aria-label="Expected value in EUR" placeholder="e.g. 2500.00" value={newVal} onChange={(e) => setNewVal(e.target.value)} />
          </div>
          <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8, marginTop: 8 }}>
            <button type="button" className="btn" onClick={onClose}>Cancel</button>
            <button type="submit" className="btn btn-primary">Create</button>
          </div>
        </form>
      </div>
    </div>
  );
}
