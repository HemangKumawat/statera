import { useEffect, useState } from 'react';
import {
  ArrowRight,
  CalendarPlus,
  CheckCircle2,
  FileSignature,
  LayoutGrid,
  List,
  Pencil,
  Plus,
  Receipt,
  Save,
} from 'lucide-react';
import type { AppRoute, BootstrapPayload, Opportunity } from '../types';
import { fmtEur, fmtEurCompact, parseEurToMinor, postJson } from '../api';
import { ChatterDrawer } from '../components/ChatterDrawer';

interface Props {
  data: BootstrapPayload;
  focusId?: number | null;
  onClearFocus?: () => void;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
  onNavigate: (route: AppRoute) => void;
}

const STAGES = [
  { key: 'Anfrage', label: 'Anfrage', prob: 15 },
  { key: 'Qualifiziert', label: 'Qualifiziert', prob: 30 },
  { key: 'Besichtigung', label: 'Besichtigung', prob: 50 },
  { key: 'Angebot', label: 'Angebot', prob: 65 },
  { key: 'Option', label: 'Option', prob: 85 },
  { key: 'Gewonnen', label: 'Gewonnen', prob: 100 },
];

export function PipelineView({ data, focusId, onClearFocus, onRefresh, onNotify, onNavigate }: Props) {
  const [viewMode, setViewMode] = useState<'kanban' | 'list'>('kanban');
  const [dragId, setDragId] = useState<number | null>(null);
  const [dropStage, setDropStage] = useState<string | null>(null);
  const [selectedDeal, setSelectedDeal] = useState<Opportunity | null>(null);
  const [editing, setEditing] = useState(false);
  const [showNew, setShowNew] = useState(false);

  const [newContactId, setNewContactId] = useState<number>(data.contacts[0]?.id ?? 1);
  const [newTitle, setNewTitle] = useState('');
  const [newStage, setNewStage] = useState('Anfrage');
  const [newVal, setNewVal] = useState('4500.00');

  const [edTitle, setEdTitle] = useState('');
  const [edVal, setEdVal] = useState('0.00');
  const [edStage, setEdStage] = useState('Anfrage');
  const [edStatus, setEdStatus] = useState('open');
  const [edClose, setEdClose] = useState('');
  const [edLostReason, setEdLostReason] = useState('');

  useEffect(() => {
    if (focusId) {
      const found = data.opportunities.find((o) => o.id === focusId);
      if (found) {
        setSelectedDeal(found);
        setEditing(false);
      }
      onClearFocus?.();
    }
  }, [focusId, data.opportunities, onClearFocus]);

  const openDeal = (opp: Opportunity) => {
    setSelectedDeal(opp);
    setEdTitle(opp.title);
    setEdVal((opp.monetary_value_minor / 100).toFixed(2));
    setEdStage(opp.stage_name);
    setEdStatus(opp.status);
    setEdClose(opp.expected_close ?? '');
    setEdLostReason(opp.lost_reason ?? '');
    setEditing(false);
  };

  const contactById = (id: number) => data.contacts.find((c) => c.id === id);

  const moveStage = async (oppId: number, stage: string) => {
    try {
      await postJson(`/api/v2/opportunities/${oppId}/stage`, { stage_name: stage });
      onNotify(`Deal moved to ${stage}`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const handleSaveEdit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!selectedDeal) return;
    try {
      const res = await postJson<{ opportunity?: Opportunity }>(`/api/v2/opportunities/${selectedDeal.id}/edit`, {
        title: edTitle.trim(),
        stage_name: edStage,
        monetary_value_minor: parseEurToMinor(edVal),
        status: edStatus,
        expected_close: edClose.trim(),
        lost_reason: edLostReason.trim(),
      });
      onNotify(`Saved deal '${edTitle.trim()}'`);
      setEditing(false);
      if (res.opportunity) {
        setSelectedDeal({ ...res.opportunity, expected_close: edClose, lost_reason: edLostReason });
      }
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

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
      setShowNew(false);
      onNotify(`Deal '${newTitle.trim()}' created in ${newStage}`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const convertToOrder = async (opp: Opportunity) => {
    try {
      const res = await postJson<{ order?: { reference: string } }>(`/api/v2/opportunities/${opp.id}/convert`);
      onNotify(`Won! Created Sales Order ${res.order?.reference ?? ''}`);
      await onRefresh();
      setSelectedDeal(null);
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const sendContract = async (opp: Opportunity) => {
    const c = contactById(opp.contact_id);
    const tmpl = data.sign_templates[0];
    if (!tmpl) {
      onNotify('No E-Sign template configured', true);
      return;
    }
    try {
      await postJson('/api/v2/sign/requests', {
        template_id: tmpl.id,
        title: `Vertrag · ${opp.title}`,
        signer_name: c?.name ?? 'Guest',
        signer_email: c?.email_lower || 'guest@example.de',
        opportunity_id: opp.id,
      });
      onNotify(`E-Sign contract link created for ${c?.name ?? opp.title}`);
      await onRefresh();
      onNavigate('sign');
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const totalOpen = data.opportunities
    .filter((o) => o.status === 'open')
    .reduce((s, o) => s + o.monetary_value_minor, 0);
  const weightedForecast = data.opportunities.reduce((s, o) => {
    const st = STAGES.find((x) => x.key === o.stage_name);
    const prob = o.status === 'won' ? 100 : o.status === 'lost' ? 0 : (st?.prob ?? 30);
    return s + Math.round((o.monetary_value_minor * prob) / 100);
  }, 0);

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 12 }}>
        <div style={{ display: 'flex', gap: 16, alignItems: 'center', flexWrap: 'wrap' }}>
          <div>
            <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>Open pipeline</div>
            <strong className="num" style={{ fontSize: 18 }}>{fmtEur(totalOpen)}</strong>
          </div>
          <div style={{ borderLeft: '1px solid var(--border)', paddingLeft: 16 }}>
            <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>Weighted forecast</div>
            <strong className="num" style={{ fontSize: 18, color: 'var(--ok)' }}>{fmtEur(weightedForecast)}</strong>
          </div>
        </div>

        <div style={{ display: 'flex', gap: 8, alignItems: 'center' }}>
          <div className="seg-toggle">
            <button
              className={`seg-btn ${viewMode === 'kanban' ? 'active' : ''}`}
              onClick={() => setViewMode('kanban')}
            >
              <LayoutGrid size={13} style={{ marginRight: 4 }} />
              Kanban
            </button>
            <button
              className={`seg-btn ${viewMode === 'list' ? 'active' : ''}`}
              onClick={() => setViewMode('list')}
            >
              <List size={13} style={{ marginRight: 4 }} />
              List
            </button>
          </div>
          <button className="btn btn-primary" onClick={() => setShowNew(true)}>
            <Plus size={15} /> New Deal
          </button>
        </div>
      </div>

      {viewMode === 'kanban' ? (
        <div className="kanban-board">
          {STAGES.map((stage) => {
            const items = data.opportunities.filter((o) => o.stage_name === stage.key);
            const sum = items.reduce((s, o) => s + o.monetary_value_minor, 0);
            const isOver = dropStage === stage.key;
            return (
              <div
                key={stage.key}
                className={`kanban-col ${isOver ? 'drop-over' : ''}`}
                onDragOver={(e) => {
                  e.preventDefault();
                  setDropStage(stage.key);
                }}
                onDragLeave={() => setDropStage(null)}
                onDrop={(e) => {
                  e.preventDefault();
                  setDropStage(null);
                  const idStr = e.dataTransfer.getData('text/plain');
                  const id = Number.parseInt(idStr, 10) || dragId;
                  if (id) void moveStage(id, stage.key);
                  setDragId(null);
                }}
              >
                <div style={{ padding: '12px 12px 10px', borderBottom: '1px solid var(--border)', display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                  <div>
                    <div style={{ fontWeight: 700, fontSize: 13 }}>{stage.label}</div>
                    <div className="num" style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                      {fmtEurCompact(sum)} · {stage.prob}%
                    </div>
                  </div>
                  <span className="badge badge-neutral">{items.length}</span>
                </div>

                <div style={{ padding: 10, display: 'flex', flexDirection: 'column', gap: 8, flex: 1 }}>
                  {items.map((opp) => {
                    const c = contactById(opp.contact_id);
                    return (
                      <div
                        key={opp.id}
                        draggable
                        onDragStart={(e) => {
                          setDragId(opp.id);
                          e.dataTransfer.setData('text/plain', String(opp.id));
                        }}
                        className="kanban-card"
                        onClick={() => openDeal(opp)}
                      >
                        <div style={{ fontWeight: 700, fontSize: 13.5, marginBottom: 4 }}>{opp.title}</div>
                        <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginBottom: 8 }}>
                          {c?.name ?? `Contact #${opp.contact_id}`} · {c?.preferred_venue ?? 'Tegeler Seeterrassen'}
                        </div>
                        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 6 }}>
                          <strong className="num" style={{ fontSize: 13.5 }}>
                            {fmtEur(opp.monetary_value_minor)}
                          </strong>
                          {opp.converted_order_id ? (
                            <span className="badge badge-ok">
                              <CheckCircle2 size={11} /> Order #{opp.converted_order_id}
                            </span>
                          ) : (
                            <span className="badge badge-neutral">
                              {opp.expected_close ? opp.expected_close : `Score ${c?.lead_score ?? 60}`}
                            </span>
                          )}
                        </div>
                      </div>
                    );
                  })}
                  {items.length === 0 && (
                    <div style={{ fontSize: 12, color: 'var(--ink-muted)', textAlign: 'center', padding: '24px 8px' }}>
                      Drop deals here
                    </div>
                  )}
                </div>
              </div>
            );
          })}
        </div>
      ) : (
        <div className="card">
          <div className="table-wrap">
            <table className="data-table">
              <thead>
                <tr>
                  <th>Deal</th>
                  <th>Contact</th>
                  <th>Stage</th>
                  <th>Value</th>
                  <th>Expected Close</th>
                  <th>Status</th>
                  <th>Action</th>
                </tr>
              </thead>
              <tbody>
                {data.opportunities.map((opp) => {
                  const c = contactById(opp.contact_id);
                  return (
                    <tr key={opp.id} style={{ cursor: 'pointer' }} onClick={() => openDeal(opp)}>
                      <td style={{ fontWeight: 700 }}>{opp.title}</td>
                      <td>{c?.name ?? `#${opp.contact_id}`}</td>
                      <td><span className="badge badge-info">{opp.stage_name}</span></td>
                      <td className="num" style={{ fontWeight: 600 }}>{fmtEur(opp.monetary_value_minor)}</td>
                      <td className="num" style={{ fontSize: 12.5 }}>{opp.expected_close || '—'}</td>
                      <td>
                        <span className={`badge ${opp.status === 'won' ? 'badge-ok' : opp.status === 'lost' ? 'badge-danger' : 'badge-neutral'}`}>
                          {opp.status}
                        </span>
                      </td>
                      <td onClick={(e) => e.stopPropagation()}>
                        {!opp.converted_order_id && (
                          <button className="btn btn-sm btn-primary" onClick={() => void convertToOrder(opp)}>
                            Mark Won → Order
                          </button>
                        )}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        </div>
      )}

      {showNew && (
        <div className="modal-backdrop" onClick={() => setShowNew(false)}>
          <div className="modal-card" onClick={(e) => e.stopPropagation()}>
            <div className="card-head">
              <h3 className="card-title">Create Pipeline Opportunity</h3>
              <button className="btn btn-sm" onClick={() => setShowNew(false)}>Close</button>
            </div>
            <form onSubmit={handleCreate} className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div>
                <label className="field-label">Deal title</label>
                <input
                  className="input"
                  required
                  placeholder="e.g. Sommerfest Spree Robotics (140p)"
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
                    {STAGES.map((s) => (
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
                <button type="button" className="btn" onClick={() => setShowNew(false)}>Cancel</button>
                <button type="submit" className="btn btn-primary">Create Deal</button>
              </div>
            </form>
          </div>
        </div>
      )}

      <ChatterDrawer
        open={selectedDeal !== null}
        onClose={() => setSelectedDeal(null)}
        title={selectedDeal?.title ?? ''}
        subtitle={
          selectedDeal
            ? `${contactById(selectedDeal.contact_id)?.name ?? ''} · ${fmtEur(selectedDeal.monetary_value_minor)} · ${selectedDeal.stage_name}`
            : ''
        }
        recordType="deal"
        recordId={selectedDeal?.id ?? 0}
        onNotify={onNotify}
      >
        {selectedDeal && (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
              <div className="field-label" style={{ margin: 0 }}>Stage &amp; Record Details</div>
              <button className="btn btn-sm" onClick={() => setEditing((v) => !v)}>
                <Pencil size={12} /> {editing ? 'Cancel Edit' : 'Edit Deal'}
              </button>
            </div>

            {editing ? (
              <form onSubmit={handleSaveEdit} style={{ display: 'flex', flexDirection: 'column', gap: 10, padding: 12, background: 'var(--surface-2)', borderRadius: 'var(--radius-sm)' }}>
                <div>
                  <label className="field-label">Title</label>
                  <input className="input" required value={edTitle} onChange={(e) => setEdTitle(e.target.value)} />
                </div>
                <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
                  <div>
                    <label className="field-label">Value (EUR)</label>
                    <input className="input num" value={edVal} onChange={(e) => setEdVal(e.target.value)} />
                  </div>
                  <div>
                    <label className="field-label">Expected Close</label>
                    <input type="date" className="input num" value={edClose} onChange={(e) => setEdClose(e.target.value)} />
                  </div>
                </div>
                <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
                  <div>
                    <label className="field-label">Stage</label>
                    <select className="select" value={edStage} onChange={(e) => setEdStage(e.target.value)}>
                      {STAGES.map((s) => (
                        <option key={s.key} value={s.key}>{s.label}</option>
                      ))}
                    </select>
                  </div>
                  <div>
                    <label className="field-label">Status</label>
                    <select className="select" value={edStatus} onChange={(e) => setEdStatus(e.target.value)}>
                      <option value="open">Open</option>
                      <option value="won">Won</option>
                      <option value="lost">Lost</option>
                    </select>
                  </div>
                </div>
                {edStatus === 'lost' && (
                  <div>
                    <label className="field-label">Lost Reason</label>
                    <input className="input" placeholder="Budget / Date unavailable / Competitor" value={edLostReason} onChange={(e) => setEdLostReason(e.target.value)} />
                  </div>
                )}
                <button type="submit" className="btn btn-primary btn-sm">
                  <Save size={13} /> Save Changes (ML-DSA-65 Audited)
                </button>
              </form>
            ) : (
              <div>
                <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
                  {STAGES.map((st) => (
                    <button
                      key={st.key}
                      type="button"
                      className={`btn btn-sm ${selectedDeal.stage_name === st.key ? 'btn-primary' : ''}`}
                      onClick={() => {
                        void moveStage(selectedDeal.id, st.key);
                        setSelectedDeal({ ...selectedDeal, stage_name: st.key });
                      }}
                    >
                      {st.label}
                    </button>
                  ))}
                </div>
                {(selectedDeal.expected_close || selectedDeal.lost_reason) && (
                  <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginTop: 8 }}>
                    {selectedDeal.expected_close && <>Close: <strong className="num">{selectedDeal.expected_close}</strong> · </>}
                    {selectedDeal.lost_reason && <>Lost reason: <strong>{selectedDeal.lost_reason}</strong></>}
                  </div>
                )}
              </div>
            )}

            <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
              {!selectedDeal.converted_order_id && (
                <button className="btn btn-ok btn-sm" onClick={() => void convertToOrder(selectedDeal)}>
                  <Receipt size={14} /> Mark Won → Sales Order
                </button>
              )}
              <button className="btn btn-sm" onClick={() => void sendContract(selectedDeal)}>
                <FileSignature size={14} /> Send Banquet Contract (E-Sign)
              </button>
              <button
                className="btn btn-sm"
                onClick={() => {
                  setSelectedDeal(null);
                  onNavigate('banquet');
                }}
              >
                <CalendarPlus size={14} /> Schedule Hall <ArrowRight size={12} />
              </button>
            </div>
          </div>
        )}
      </ChatterDrawer>
    </div>
  );
}
