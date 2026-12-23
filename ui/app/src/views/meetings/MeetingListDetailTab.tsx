import { useCallback, useEffect, useRef, useState } from 'react';
import {
  Archive,
  Briefcase,
  Check,
  FileText,
  Lock,
  RefreshCw,
  Search,
  ShieldCheck,
  Unlock,
  UserPlus,
} from 'lucide-react';
import type { MeetingDetail, MeetingsOverviewPayload } from '../../types';
import { getJson, humanizeEnum, postJson } from '../../api';
import { MeetingRecapComposer } from './MeetingRecapComposer';

interface Props {
  overview: MeetingsOverviewPayload;
  selectedId: number | null;
  onSelect: (id: number | null) => void;
  onReload: () => Promise<void>;
  onRefreshApp: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function MeetingListDetailTab({
  overview,
  selectedId,
  onSelect,
  onReload,
  onRefreshApp,
  onNotify,
}: Props) {
  const [query, setQuery] = useState('');
  const [detail, setDetail] = useState<MeetingDetail | null>(null);
  const [detailErr, setDetailErr] = useState('');
  const [loadingDetail, setLoadingDetail] = useState(false);
  const [showTranscript, setShowTranscript] = useState(false);
  const [busyAction, setBusyAction] = useState<string | null>(null);
  const [dealEur, setDealEur] = useState('4500');
  const [linkSelect, setLinkSelect] = useState<Record<number, string>>({});
  const reqSeqRef = useRef(0);
  const selectedIdRef = useRef<number | null>(selectedId);
  selectedIdRef.current = selectedId;

  const filtered = overview.meetings.filter((m) => {
    const q = query.trim().toLowerCase();
    if (!q) return true;
    return m.title.toLowerCase().includes(q) || m.summary.toLowerCase().includes(q);
  });

  const loadDetail = useCallback(async (id: number | null) => {
    const seq = ++reqSeqRef.current;
    setShowTranscript(false);
    setDealEur('4500');
    setDetailErr('');
    if (!id) {
      setDetail(null);
      setLoadingDetail(false);
      return;
    }
    setLoadingDetail(true);
    try {
      const res = await getJson<{ ok: boolean; meeting: MeetingDetail }>(`/api/v3/meetings/${id}`);
      if (seq !== reqSeqRef.current) return;
      setDetail(res.meeting);
    } catch (e) {
      if (seq !== reqSeqRef.current) return;
      setDetail(null);
      setDetailErr(e instanceof Error ? e.message : String(e));
    } finally {
      if (seq === reqSeqRef.current) setLoadingDetail(false);
    }
  }, []);

  useEffect(() => {
    void loadDetail(selectedId);
  }, [selectedId, loadDetail]);

  const togglePrivacy = async () => {
    if (!detail) return;
    const targetId = detail.id;
    setBusyAction('privacy');
    try {
      const res = await postJson<{ meeting: MeetingDetail }>(`/api/v3/meetings/${targetId}/privacy`, {
        value: !detail.is_private,
      });
      if (selectedIdRef.current === targetId) setDetail(res.meeting);
      onNotify(res.meeting.is_private ? 'Locked private and purged from search index' : 'Unlocked and indexed locally');
      await onReload();
    } catch (e) {
      onNotify(e instanceof Error ? e.message : String(e), true);
    } finally {
      setBusyAction(null);
    }
  };

  const reanalyze = async () => {
    if (!detail) return;
    const targetId = detail.id;
    setBusyAction('analyze');
    try {
      const res = await postJson<{ meeting: MeetingDetail; provider: string }>(`/api/v3/meetings/${targetId}/analyze`, {});
      if (selectedIdRef.current === targetId) setDetail(res.meeting);
      onNotify(`Refreshed summary via ${res.provider}`);
      await onReload();
    } catch (e) {
      onNotify(e instanceof Error ? e.message : String(e), true);
    } finally {
      setBusyAction(null);
    }
  };

  const createDeal = async () => {
    if (!detail) return;
    setBusyAction('deal');
    try {
      const cents = Math.max(0, Math.round(Number(dealEur || '0') * 100));
      const res = await postJson<{ deal: { title: string } }>(`/api/v3/meetings/${detail.id}/create-deal`, {
        monetary_value_minor: cents,
        stage_name: 'Proposal',
      });
      onNotify(`Created CRM deal: ${res.deal.title}`);
      await Promise.all([onReload(), onRefreshApp()]);
    } catch (e) {
      onNotify(e instanceof Error ? e.message : String(e), true);
    } finally {
      setBusyAction(null);
    }
  };

  const archiveMeeting = async () => {
    if (!detail) return;
    const targetId = detail.id;
    setBusyAction('archive');
    try {
      await postJson(`/api/v3/meetings/${targetId}/archive`, { value: true });
      onNotify('Meeting archived');
      if (selectedIdRef.current === targetId) onSelect(null);
      await onReload();
    } catch (e) {
      onNotify(e instanceof Error ? e.message : String(e), true);
    } finally {
      setBusyAction(null);
    }
  };

  const linkParticipant = async (pid: number, displayName: string) => {
    if (!detail) return;
    const targetId = detail.id;
    setBusyAction(`link-${pid}`);
    try {
      const sel = linkSelect[pid] || '';
      const payload =
        sel && sel !== '__new__'
          ? { contact_id: Number(sel) }
          : { create_name: displayName };
      const res = await postJson<{ meeting: MeetingDetail }>(
        `/api/v3/meetings/${targetId}/participants/${pid}/link`,
        payload
      );
      if (selectedIdRef.current === targetId) setDetail(res.meeting);
      onNotify(`Linked ${displayName} to CRM contacts`);
      await Promise.all([onReload(), onRefreshApp()]);
    } catch (e) {
      onNotify(e instanceof Error ? e.message : String(e), true);
    } finally {
      setBusyAction(null);
    }
  };

  const willSendLive =
    overview.recap_settings.client_sending && !overview.recap_settings.review_mode && overview.smtp_live;
  const primaryGuestEmail =
    detail?.participants.find((p) => p.role !== 'self' && (p.contact_email || p.email_lower))?.contact_email ||
    detail?.participants.find((p) => p.role !== 'self' && p.email_lower)?.email_lower ||
    '';

  return (
    <div className="kpi-grid" style={{ alignItems: 'start' }}>
      <div className="card card-pad col-4" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
        <div style={{ position: 'relative' }}>
          <Search
            size={14}
            style={{ position: 'absolute', insetInlineStart: 10, top: '50%', transform: 'translateY(-50%)', color: 'var(--ink-muted)' }}
          />
          <input
            aria-label="Filter recorded meetings"
            className="input"
            style={{ paddingInlineStart: 32 }}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Filter calls..."
          />
        </div>

        {filtered.length === 0 ? (
          <p style={{ margin: '8px 0', fontSize: 13, color: 'var(--ink-muted)' }}>
            No meetings match this filter.
          </p>
        ) : (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
            {filtered.map((m) => (
              <button
                key={m.id}
                type="button"
                aria-pressed={selectedId === m.id}
                className={`btn ${selectedId === m.id ? 'btn-primary' : ''}`}
                style={{
                  flexDirection: 'column',
                  alignItems: 'flex-start',
                  textAlign: 'start',
                  padding: '10px 12px',
                  height: 'auto',
                  gap: 4,
                }}
                onClick={() => onSelect(m.id)}
              >
                <span style={{ display: 'flex', justifyContent: 'space-between', width: '100%', gap: 6 }}>
                  <strong style={{ fontSize: 13 }}>{m.title}</strong>
                  {m.is_private ? (
                    <Lock size={13} aria-label="Private session" />
                  ) : m.overall_score !== null ? (
                    <span className="badge">{m.overall_score}/10</span>
                  ) : null}
                </span>
                <span style={{ fontSize: 11.5, opacity: 0.85, fontWeight: 400 }}>
                  {m.occurred_at.slice(0, 10)}, {m.open_promises} open promises
                </span>
              </button>
            ))}
          </div>
        )}
      </div>

      <div className="card card-pad col-8" style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
        {loadingDetail && <div className="skeleton" style={{ height: 260 }} />}
        {!loadingDetail && detailErr && (
          <p role="alert" style={{ margin: 0, fontSize: 13.5, color: 'var(--danger)' }}>
            Could not load meeting details: {detailErr}
          </p>
        )}
        {!loadingDetail && !detailErr && !detail && (
          <p style={{ margin: 0, fontSize: 13.5, color: 'var(--ink-muted)' }}>
            Select a meeting on the left or import a transcript to view its summary, call scorecard, participants, and safe recap composer.
          </p>
        )}
        {!loadingDetail && detail && (
          <>
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'flex-start', flexWrap: 'wrap', gap: 10 }}>
              <div>
                <h2 style={{ margin: 0, fontSize: 17 }}>{detail.title}</h2>
                <div style={{ fontSize: 12.5, color: 'var(--ink-muted)', marginTop: 4 }}>
                  {detail.occurred_at.slice(0, 16).replace('T', ' ')}, {detail.duration_mins} min, source: {humanizeEnum(detail.external_source)}
                </div>
              </div>
              <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
                <button
                  type="button"
                  aria-pressed={detail.is_private}
                  className={`btn btn-sm ${detail.is_private ? 'btn-primary' : ''}`}
                  disabled={busyAction !== null}
                  onClick={() => void togglePrivacy()}
                >
                  {detail.is_private ? <Unlock size={13} /> : <Lock size={13} />}
                  {detail.is_private ? 'Unlock Private' : 'Lock Private'}
                </button>
                {!detail.is_private && (
                  <button
                    type="button"
                    className="btn btn-sm"
                    disabled={busyAction !== null}
                    onClick={() => void reanalyze()}
                  >
                    <RefreshCw size={13} /> Refresh Summary
                  </button>
                )}
                <button type="button" className="btn btn-sm" disabled={busyAction !== null} onClick={() => void archiveMeeting()}>
                  <Archive size={13} /> Archive
                </button>
              </div>
            </div>

            {detail.is_private && (
              <div
                style={{
                  padding: '10px 12px',
                  borderRadius: 10,
                  border: '1px solid var(--border)',
                  background: 'var(--surface-2)',
                  fontSize: 12.5,
                  display: 'flex',
                  alignItems: 'center',
                  gap: 8,
                }}
              >
                <ShieldCheck size={15} />
                <span>
                  Private lock active: excluded from Meeting Search, Daily Brief, Weekly Digest, Recap Emails, Warmest Intro Graph, external AI connectors, and agent tools.
                </span>
              </div>
            )}

            <div>
              <h3 style={{ margin: '0 0 6px', fontSize: 13.5 }}>Summary</h3>
              <p style={{ margin: 0, fontSize: 13.5, lineHeight: 1.55 }}>{detail.summary}</p>
            </div>

            {detail.scorecard && (
              <div
                style={{
                  padding: 12,
                  borderRadius: 12,
                  background: 'var(--surface-2)',
                  border: '1px solid var(--border)',
                  display: 'flex',
                  flexDirection: 'column',
                  gap: 8,
                }}
              >
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 8 }}>
                  <strong style={{ fontSize: 13.5 }}>Call Scorecard</strong>
                  <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
                    <span className="badge badge-ok">Score {detail.scorecard.overall}/10</span>
                    <span className="badge">You spoke {detail.scorecard.talk_ratio_self_pct}%</span>
                    <span className={`badge ${detail.scorecard.price_discussed ? 'badge-ok' : ''}`}>
                      {detail.scorecard.price_discussed ? 'Price discussed' : 'No price yet'}
                    </span>
                    <span className={`badge ${detail.scorecard.next_step_locked ? 'badge-ok' : 'badge-warn'}`}>
                      {detail.scorecard.next_step_locked ? 'Next step locked' : 'Next step open'}
                    </span>
                  </div>
                </div>
                <p style={{ margin: 0, fontSize: 13, color: 'var(--ink-muted)' }}>{detail.scorecard.coaching}</p>
                {detail.scorecard.hesitations.length > 0 && (
                  <div style={{ fontSize: 12.5 }}>
                    <strong>Hesitations surfaced:</strong> {detail.scorecard.hesitations.join('; ')}
                  </div>
                )}
              </div>
            )}

            <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(240px, 1fr))', gap: 12 }}>
              <div>
                <h3 style={{ margin: '0 0 8px', fontSize: 13.5 }}>Who Was There</h3>
                <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                  {detail.participants.map((p) => (
                    <div
                      key={p.id}
                      style={{
                        padding: '8px 10px',
                        borderRadius: 10,
                        border: '1px solid var(--border)',
                        display: 'flex',
                        flexDirection: 'column',
                        gap: 6,
                      }}
                    >
                      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 6 }}>
                        <strong style={{ fontSize: 13 }}>{p.contact_name || p.display_name}</strong>
                        <span className="badge">{p.talk_pct}% talk</span>
                      </div>
                      {p.contact_id ? (
                        <span style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
                          <Check size={12} /> Linked CRM contact {p.contact_email ? `(${p.contact_email})` : ''}
                        </span>
                      ) : detail.is_private ? (
                        <span style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
                          Private session speaker (CRM linking disabled while locked)
                        </span>
                      ) : p.role !== 'self' ? (
                        <div style={{ display: 'flex', gap: 6, alignItems: 'center' }}>
                          <select
                            aria-label={`Link speaker ${p.display_name} to CRM contact`}
                            className="input"
                            style={{ fontSize: 12, padding: '4px 8px', minWidth: 0, flex: 1 }}
                            value={linkSelect[p.id] ?? '__new__'}
                            onChange={(e) => setLinkSelect((cur) => ({ ...cur, [p.id]: e.target.value }))}
                          >
                            <option value="__new__">Create new CRM contact</option>
                            {overview.contacts.map((c) => (
                              <option key={c.id} value={String(c.id)}>
                                {c.name}
                              </option>
                            ))}
                          </select>
                          <button
                            type="button"
                            className="btn btn-sm"
                            disabled={busyAction !== null}
                            onClick={() => void linkParticipant(p.id, p.display_name)}
                          >
                            <UserPlus size={12} /> Link
                          </button>
                        </div>
                      ) : (
                        <span style={{ fontSize: 12, color: 'var(--ink-muted)' }}>Host speaker</span>
                      )}
                    </div>
                  ))}
                </div>
              </div>

              <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
                <h3 style={{ margin: 0, fontSize: 13.5 }}>Decisions & Pipeline</h3>
                {detail.decisions.length === 0 ? (
                  <p style={{ margin: 0, fontSize: 12.5, color: 'var(--ink-muted)' }}>No explicit decisions detected.</p>
                ) : (
                  <ul style={{ margin: 0, paddingInlineStart: 18, fontSize: 13, display: 'flex', flexDirection: 'column', gap: 4 }}>
                    {detail.decisions.map((d, i) => (
                      <li key={i}>{d}</li>
                    ))}
                  </ul>
                )}
                {!detail.is_private && (
                  <div style={{ display: 'flex', gap: 8, alignItems: 'flex-end', marginTop: 4 }}>
                    <div style={{ flex: 1 }}>
                      <label htmlFor="deal-eur-input" style={{ display: 'block', fontSize: 12, color: 'var(--ink-muted)', marginBottom: 4 }}>
                        Create CRM Deal (EUR)
                      </label>
                      <input
                        id="deal-eur-input"
                        type="number"
                        className="input"
                        value={dealEur}
                        onChange={(e) => setDealEur(e.target.value)}
                      />
                    </div>
                    <button type="button" className="btn btn-sm" disabled={busyAction !== null} onClick={() => void createDeal()}>
                      <Briefcase size={13} /> Create Deal
                    </button>
                  </div>
                )}
              </div>
            </div>

            {!detail.is_private && (
              <MeetingRecapComposer
                key={`${detail.id}:${primaryGuestEmail}`}
                meetingId={detail.id}
                initialEmail={primaryGuestEmail}
                initialSubject={`Recap: ${detail.title}`}
                willSendLive={willSendLive}
                onSaved={onReload}
                onNotify={onNotify}
              />
            )}

            <div>
              <button type="button" className="btn btn-sm" onClick={() => setShowTranscript((v) => !v)}>
                <FileText size={13} /> {showTranscript ? 'Hide Transcript' : 'Show Full Transcript'}
              </button>
              {showTranscript && (
                <pre
                  style={{
                    marginTop: 10,
                    padding: 12,
                    borderRadius: 10,
                    background: 'var(--surface-2)',
                    border: '1px solid var(--border)',
                    fontSize: 12.5,
                    whiteSpace: 'pre-wrap',
                    overflowWrap: 'anywhere',
                    maxHeight: 320,
                    overflowY: 'auto',
                    fontFamily: 'inherit',
                  }}
                >
                  {detail.transcript || 'No transcript text recorded.'}
                </pre>
              )}
            </div>
          </>
        )}
      </div>
    </div>
  );
}
