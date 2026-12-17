import { useEffect, useState } from 'react';
import { Bot, CheckCircle2, ExternalLink, Globe, MessageSquare, Send, ShieldCheck, Ticket, UserCheck } from 'lucide-react';
import type {
  SupportMessage,
  SupportSession,
  SupportTicket,
  SupportTicketReply,
  SupportWidgetConfig,
} from '../../types';
import { fmtDateTime, postJson } from '../../api';

interface Props {
  config: SupportWidgetConfig;
  sessions: SupportSession[];
  tickets: SupportTicket[];
  onReload: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function SupportTicketsPanel({ config, sessions, tickets, onReload, onNotify }: Props) {
  const [selectedSessionId, setSelectedSessionId] = useState<number>(sessions[0]?.id ?? 0);
  const [sessionMsgs, setSessionMsgs] = useState<SupportMessage[]>([]);
  const [liveReply, setLiveReply] = useState('');
  const [selectedTicketId, setSelectedTicketId] = useState<number>(tickets[0]?.id ?? 0);
  const [ticketReplies, setTicketReplies] = useState<SupportTicketReply[]>([]);
  const [ticketReplyText, setTicketReplyText] = useState('');
  const [newSubj, setNewSubj] = useState('');
  const [newBody, setNewBody] = useState('');
  const [newEmail, setNewEmail] = useState('');
  const [newVis, setNewVis] = useState<'private' | 'public'>('private');
  const [verifyingDns, setVerifyingDns] = useState(false);

  const activeSession = sessions.find((s) => s.id === selectedSessionId) ?? sessions[0];
  const activeTicket = tickets.find((t) => t.id === selectedTicketId) ?? tickets[0];

  useEffect(() => {
    if (!activeSession) {
      setSessionMsgs([]);
      return;
    }
    void fetch(`/api/v3/support/sessions/${activeSession.id}/messages`, { credentials: 'same-origin' })
      .then((r) => r.json())
      .then((j: { messages?: SupportMessage[] }) => setSessionMsgs(j.messages ?? []))
      .catch(() => setSessionMsgs([]));
  }, [activeSession?.id, sessions.length]);

  useEffect(() => {
    if (!activeTicket) {
      setTicketReplies([]);
      return;
    }
    void fetch(`/api/v3/support/tickets/${activeTicket.id}/replies`, { credentials: 'same-origin' })
      .then((r) => r.json())
      .then((j: { replies?: SupportTicketReply[] }) => setTicketReplies(j.replies ?? []))
      .catch(() => setTicketReplies([]));
  }, [activeTicket?.id, tickets.length]);

  const sendLiveSessionReply = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!activeSession || !liveReply.trim()) return;
    try {
      await postJson(`/api/v3/support/sessions/${activeSession.id}/reply`, { body: liveReply.trim() });
      setLiveReply('');
      const r = await fetch(`/api/v3/support/sessions/${activeSession.id}/messages`, { credentials: 'same-origin' });
      if (r.ok) {
        const j = (await r.json()) as { messages?: SupportMessage[] };
        setSessionMsgs(j.messages ?? []);
      }
      onNotify('Reply pushed live to visitor widget via SSE & logged to Unified Inbox');
      await onReload();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const toggleTakeover = async () => {
    if (!activeSession) return;
    try {
      await postJson(`/api/v3/support/sessions/${activeSession.id}/takeover`, {
        human_takeover: !activeSession.escalated_to_human,
      });
      onNotify(activeSession.escalated_to_human ? 'AI Auto-Reply resumed' : 'Human takeover active (AI paused)');
      await onReload();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const createTicket = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!newSubj.trim()) return;
    try {
      await postJson('/api/v3/support/tickets', {
        requester_name: newEmail.split('@')[0] || 'Guest',
        requester_email: newEmail.trim(),
        subject: newSubj.trim(),
        body: newBody.trim() || newSubj.trim(),
        visibility: newVis,
        priority: 'normal',
      });
      setNewSubj('');
      setNewBody('');
      setNewEmail('');
      onNotify('Support ticket created');
      await onReload();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const replyToTicket = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!activeTicket || !ticketReplyText.trim()) return;
    try {
      await postJson(`/api/v3/support/tickets/${activeTicket.id}/replies`, {
        body: ticketReplyText.trim(),
        internal_note: false,
      });
      setTicketReplyText('');
      const r = await fetch(`/api/v3/support/tickets/${activeTicket.id}/replies`, { credentials: 'same-origin' });
      const j = (await r.json()) as { replies?: SupportTicketReply[] };
      setTicketReplies(j.replies ?? []);
      onNotify('Ticket reply posted');
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const verifyDomain = async (sandboxConfirm: boolean) => {
    setVerifyingDns(true);
    try {
      const res = await postJson<{ ok: boolean; verified: boolean; detail: string }>('/api/v3/support/domain/verify', {
        sandbox_confirm: sandboxConfirm,
      });
      onNotify(res.detail, !res.verified);
      await onReload();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setVerifyingDns(false);
    }
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      {/* Customer Portal & Host-Locked Custom Domain Card */}
      <div className="card card-pad" style={{ display: 'flex', flexWrap: 'wrap', gap: 14, alignItems: 'center', justifyContent: 'space-between' }}>
        <div style={{ flex: 1, minWidth: 260 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, fontWeight: 700, fontSize: 14.5 }}>
            <Globe size={15} /> Customer Support Portal & Host-Locked Custom Domain
            {config.dns_verified ? (
              <span className="badge badge-ok"><CheckCircle2 size={11} /> DNS Verified</span>
            ) : (
              <span className="badge badge-neutral">DNS TXT Pending</span>
            )}
          </div>
          <div style={{ fontSize: 12.5, color: 'var(--ink-muted)', marginTop: 4 }}>
            Tenant resolution is strictly locked to the HTTP <code>Host</code> header (Lean-4-proved: spoofed <code>X-Tenant-Id</code> headers are ignored).
            {config.custom_domain && (
              <>
                {' '}Add TXT record <code>{config.dns_challenge_record}</code> = <code>{config.dns_challenge_token}</code>.
              </>
            )}
          </div>
        </div>
        <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
          <a className="btn btn-sm" href={`/support/${config.support_portal_slug}`} target="_blank" rel="noopener noreferrer">
            <ExternalLink size={13} /> Open Portal (/support/{config.support_portal_slug})
          </a>
          {config.custom_domain && (
            <>
              <button className="btn btn-sm" disabled={verifyingDns} onClick={() => void verifyDomain(false)}>
                <ShieldCheck size={13} /> Verify Live DNS TXT
              </button>
              <button className="btn btn-primary btn-sm" disabled={verifyingDns} onClick={() => void verifyDomain(true)}>
                Sandbox Verify
              </button>
            </>
          )}
        </div>
      </div>

      {/* Live Widget Sessions + Human SSE Takeover */}
      <div className="kpi-grid">
        <div className="card card-pad col-6" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
            <strong style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 14.5 }}>
              <MessageSquare size={15} /> Live Widget Sessions ({sessions.length})
            </strong>
            {activeSession && (
              <button className="btn btn-sm" onClick={() => void toggleTakeover()}>
                {activeSession.escalated_to_human ? <><Bot size={12} /> Resume AI</> : <><UserCheck size={12} /> Take Over (Pause AI)</>}
              </button>
            )}
          </div>

          <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
            {sessions.slice(0, 8).map((s) => (
              <button
                key={s.id}
                type="button"
                className={`btn btn-sm ${activeSession?.id === s.id ? 'btn-primary' : ''}`}
                onClick={() => setSelectedSessionId(s.id)}
              >
                #{s.id} {s.visitor_name} {s.escalated_to_human ? '· Human' : s.ai_resolved ? '· AI ✓' : ''}
              </button>
            ))}
            {sessions.length === 0 && (
              <div style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>
                Send a message in Widget Studio to start a live widget session here!
              </div>
            )}
          </div>

          {activeSession && (
            <>
              <div style={{ maxHeight: 220, overflowY: 'auto', display: 'flex', flexDirection: 'column', gap: 6, padding: 10, borderRadius: 'var(--radius-sm)', background: 'var(--bg)' }}>
                {sessionMsgs.map((m) => (
                  <div key={m.id} style={{ fontSize: 12.5, padding: '6px 9px', borderRadius: 8, background: m.sender_role === 'visitor' ? 'var(--brand-soft)' : 'var(--surface)', border: '1px solid var(--border)' }}>
                    <div style={{ fontSize: 10.5, color: 'var(--ink-muted)', marginBottom: 2 }}>
                      <strong>{m.sender_role.toUpperCase()}</strong> · {fmtDateTime(m.created_at)} {m.action_taken ? `· ${m.action_taken}` : ''}
                    </div>
                    <div style={{ whiteSpace: 'pre-wrap' }}>{m.body}</div>
                  </div>
                ))}
              </div>
              <form onSubmit={sendLiveSessionReply} style={{ display: 'flex', gap: 6 }}>
                <input className="input" aria-label="Send live human reply directly into visitor's chat iframe" placeholder="Send live human reply directly into visitor's chat iframe..." value={liveReply} onChange={(e) => setLiveReply(e.target.value)} />
                <button type="submit" className="btn btn-primary btn-sm" disabled={!liveReply.trim()}>
                  <Send size={13} /> Push SSE
                </button>
              </form>
            </>
          )}
        </div>

        {/* Support Tickets Queue & Replies */}
        <div className="card card-pad col-6" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          <strong style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 14.5 }}>
            <Ticket size={15} /> Tickets & Portal Threads ({tickets.length})
          </strong>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 6, maxHeight: 170, overflowY: 'auto' }}>
            {tickets.map((t) => (
              <div
                key={t.id}
                style={{
                  padding: '8px 10px',
                  borderRadius: 'var(--radius-sm)',
                  border: `1px solid ${activeTicket?.id === t.id ? 'var(--brand)' : 'var(--border)'}`,
                  background: activeTicket?.id === t.id ? 'var(--brand-soft)' : 'var(--surface-2)',
                  display: 'flex',
                  justifyContent: 'space-between',
                  alignItems: 'center',
                  gap: 8,
                }}
              >
                <button
                  type="button"
                  onClick={() => setSelectedTicketId(t.id)}
                  style={{ minWidth: 0, flex: 1, textAlign: 'left', border: 0, padding: 0, background: 'transparent', color: 'inherit', cursor: 'pointer' }}
                >
                  <div style={{ fontWeight: 600, fontSize: 13 }}>{t.ticket_number}: {t.subject}</div>
                  <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>{t.requester_name} ({t.visibility})</div>
                </button>
                <select
                  className="select"
                  aria-label={`Status for ticket ${t.ticket_number}`}
                  style={{ width: 120, minHeight: 26, fontSize: 11.5 }}
                  value={t.status}
                  onChange={async (e) => {
                    try {
                      await postJson(`/api/v3/support/tickets/${t.id}/status`, { status: e.target.value });
                      await onReload();
                    } catch (err) {
                      onNotify(err instanceof Error ? err.message : String(err), true);
                    }
                  }}
                >
                  <option value="open">open</option>
                  <option value="pending_customer">pending</option>
                  <option value="escalated">escalated</option>
                  <option value="resolved">resolved</option>
                  <option value="closed">closed</option>
                </select>
              </div>
            ))}
          </div>

          {activeTicket && (
            <form onSubmit={replyToTicket} style={{ display: 'flex', flexDirection: 'column', gap: 6, borderTop: '1px solid var(--border)', paddingTop: 8 }}>
              <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
                <strong>{activeTicket.ticket_number}:</strong> {activeTicket.body}
              </div>
              {ticketReplies.map((r) => (
                <div key={r.id} style={{ fontSize: 12, padding: '4px 8px', background: 'var(--surface-2)', borderRadius: 6 }}>
                  <strong>{r.author_name}:</strong> {r.body}
                </div>
              ))}
              <div style={{ display: 'flex', gap: 6 }}>
                <input className="input" aria-label="Reply to ticket" placeholder="Reply to ticket..." value={ticketReplyText} onChange={(e) => setTicketReplyText(e.target.value)} />
                <button type="submit" className="btn btn-primary btn-sm" disabled={!ticketReplyText.trim()}>Reply</button>
              </div>
            </form>
          )}

          <form onSubmit={createTicket} style={{ display: 'flex', gap: 6, flexWrap: 'wrap', borderTop: '1px solid var(--border)', paddingTop: 8 }}>
            <input className="input" style={{ flex: 2, minWidth: 140 }} aria-label="New ticket subject" placeholder="New ticket subject..." value={newSubj} onChange={(e) => setNewSubj(e.target.value)} />
            <input className="input" style={{ flex: 1, minWidth: 130 }} aria-label="Email" placeholder="Email" value={newEmail} onChange={(e) => setNewEmail(e.target.value)} />
            <select className="select" style={{ width: 96 }} value={newVis} onChange={(e) => setNewVis(e.target.value as 'private' | 'public')}>
              <option value="private">Private</option>
              <option value="public">Public</option>
            </select>
            <input className="input" style={{ width: '100%' }} aria-label="Description / public FAQ answer" placeholder="Description / public FAQ answer..." value={newBody} onChange={(e) => setNewBody(e.target.value)} />
            <button type="submit" className="btn btn-sm" disabled={!newSubj.trim()}>Create Ticket</button>
          </form>
        </div>
      </div>
    </div>
  );
}
