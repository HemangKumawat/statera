import { useEffect, useState } from 'react';
import { UserPlus } from 'lucide-react';
import type { WsTool } from '../../types';
import { postJson } from '../../api';

interface Props {
  tool: WsTool;
  isAdmin: boolean;
  privacy: boolean;
  actorEmail: string;
  onChanged: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

const TIER: Record<string, string> = {
  free: 'Free',
  reduced: 'Reduced price',
  self_host: 'Self-hosted open source',
};

function statusClass(status: string): string {
  if (status === 'active') return 'badge badge-ok';
  if (status === 'setting_up') return 'badge badge-info';
  if (status === 'paused') return 'badge badge-warn';
  return 'badge badge-neutral';
}

export function ToolCard({ tool, isAdmin, privacy, actorEmail, onChanged, onNotify }: Props) {
  const [volunteer, setVolunteer] = useState(false);
  const [assign, setAssign] = useState(false);
  const [name, setName] = useState('');
  const [email, setEmail] = useState(privacy ? '' : actorEmail);
  const [role, setRole] = useState(tool.steward_scope_hint || '');
  const [note, setNote] = useState('');
  const [markActive, setMarkActive] = useState(true);
  const [busy, setBusy] = useState('');

  useEffect(() => {
    setEmail(privacy ? '' : actorEmail);
  }, [privacy, actorEmail]);

  const run = async (label: string, url: string, body: unknown, done: string) => {
    setBusy(label);
    try {
      await postJson(url, body);
      onNotify(done);
      setVolunteer(false);
      setAssign(false);
      await onChanged();
    } catch (e) {
      onNotify(e instanceof Error ? e.message : String(e), true);
    } finally {
      setBusy('');
    }
  };

  const enroll = () => {
    if (!name.trim() || !email.includes('@')) {
      onNotify('Name and a real email are needed to volunteer', true);
      return;
    }
    void run('enroll', '/api/v3/workspace-studio/stewards/enroll', {
      tool_id: tool.id,
      applicant_name: name.trim(),
      applicant_email: email.trim(),
      role_title: role.trim(),
      note: note.trim(),
    }, 'Volunteer request sent');
  };

  return (
    <article className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
      <div style={{ display: 'flex', justifyContent: 'space-between', gap: 8, flexWrap: 'wrap' }}>
        <div>
          <h3 style={{ margin: 0, fontSize: 16, color: 'var(--ink)' }}>{tool.name}</h3>
          <p style={{ margin: '4px 0 0', color: 'var(--ink-secondary)', fontSize: 13 }}>{tool.category} · {tool.provider}</p>
        </div>
        <span className={statusClass(tool.status)}>{tool.status.replace(/_/g, ' ')}</span>
      </div>
      <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
        <span className="badge badge-brand">{TIER[tool.pricing_tier] ?? tool.pricing_tier}</span>
        <span className="badge badge-neutral">{tool.cost || 'Cost not listed'}</span>
        {tool.multi_head_capable && <span className="badge badge-info">Multi-head</span>}
      </div>
      <p style={{ margin: 0, color: 'var(--ink)', lineHeight: 1.5 }}>{tool.offer}</p>
      <p style={{ margin: 0, color: 'var(--ink-secondary)', fontSize: 13.5 }}>{tool.signal_match}</p>
      <div>
        <div className="field-label">Stewards</div>
        <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6 }}>
          {tool.stewards.length === 0 && <span className="badge badge-neutral">No steward yet</span>}
          {tool.stewards.map((s, i) => (
            <span key={`${s.name}-${i}`} className="badge badge-ok">
              {s.name}{s.role_title ? ` · ${s.role_title}` : ''}{s.email ? ` · ${s.email}` : ''}
            </span>
          ))}
        </div>
      </div>
      {tool.pending.length > 0 && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
          <div className="field-label">Pending requests</div>
          {tool.pending.map((p, i) => (
            <div key={`${p.email}-${i}`} style={{ display: 'flex', justifyContent: 'space-between', gap: 8, flexWrap: 'wrap', alignItems: 'center' }}>
              <span style={{ color: 'var(--ink)' }}>{p.name}{p.email ? ` · ${p.email}` : ''}{p.role_title ? ` · ${p.role_title}` : ''}</span>
              {isAdmin && (
                <span style={{ display: 'flex', gap: 6 }}>
                  <button
                    type="button"
                    className="btn btn-primary"
                    disabled={busy !== '' || !p.email}
                    onClick={() => void run(`yes-${p.email}`, '/api/v3/workspace-studio/stewards/decide', {
                      tool_id: tool.id, applicant_email: p.email, decision: 'approve',
                    }, 'Steward approved')}
                  >Approve</button>
                  <button
                    type="button"
                    className="btn"
                    disabled={busy !== '' || !p.email}
                    onClick={() => void run(`no-${p.email}`, '/api/v3/workspace-studio/stewards/decide', {
                      tool_id: tool.id, applicant_email: p.email, decision: 'decline',
                    }, 'Request declined')}
                  >Decline</button>
                </span>
              )}
            </div>
          ))}
          {isAdmin && privacy && <p style={{ margin: 0, color: 'var(--ink-secondary)', fontSize: 13 }}>Turn Privacy Mode off to approve or decline. Emails are hidden for screen sharing.</p>}
        </div>
      )}
      <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
        <button type="button" className="btn" aria-expanded={volunteer} onClick={() => setVolunteer((v) => !v)}>
          <UserPlus size={14} /> Volunteer to Steward
        </button>
        {isAdmin && (
          <button type="button" className="btn" aria-expanded={assign} onClick={() => setAssign((v) => !v)}>
            Assign Steward
          </button>
        )}
      </div>
      {volunteer && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
          <input className="input" aria-label="Your name" placeholder="Your name" value={name} onChange={(e) => setName(e.target.value)} />
          <input className="input" aria-label="Your email" placeholder="Email" value={email} onChange={(e) => setEmail(e.target.value)} />
          <input className="input" aria-label="Role title" placeholder="Role, for example Berlin Design Head" value={role} onChange={(e) => setRole(e.target.value)} />
          <input className="input" aria-label="Note" placeholder="Note" value={note} onChange={(e) => setNote(e.target.value)} />
          <button type="button" className="btn btn-primary" disabled={busy !== ''} onClick={enroll}>Send volunteer request</button>
        </div>
      )}
      {isAdmin && assign && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
          <input className="input" aria-label="Steward name" placeholder="Steward name" value={name} onChange={(e) => setName(e.target.value)} />
          <input className="input" aria-label="Steward email" placeholder="Steward email" value={email} onChange={(e) => setEmail(e.target.value)} />
          <input className="input" aria-label="Steward role" placeholder="Role title" value={role} onChange={(e) => setRole(e.target.value)} />
          <label style={{ display: 'flex', gap: 8, alignItems: 'center', color: 'var(--ink)', minHeight: 36 }}>
            <input type="checkbox" checked={markActive} onChange={(e) => setMarkActive(e.target.checked)} />
            Mark this tool active
          </label>
          <button
            type="button"
            className="btn btn-primary"
            disabled={busy !== ''}
            onClick={() => {
              if (!name.trim() || !email.includes('@')) {
                onNotify('Name and email are required to assign a steward', true);
                return;
              }
              void run('assign', '/api/v3/workspace-studio/stewards/assign', {
                tool_id: tool.id,
                name: name.trim(),
                email: email.trim(),
                role_title: role.trim(),
                status_override: markActive ? 'active' : '',
              }, 'Steward assigned');
            }}
          >Assign steward</button>
        </div>
      )}
    </article>
  );
}
