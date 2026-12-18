import { useState } from 'react';
import type { WsSnapshot, WsTeam } from '../../types';

interface Props {
  snapshot: WsSnapshot | null;
  syncedAt: string | null;
}

function MemberChips({ members }: { members: string[] }) {
  const [open, setOpen] = useState(false);
  const extra = members.length - 6;
  const shown = open || members.length <= 6 ? members : members.slice(0, 6);
  return (
    <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6, alignItems: 'center' }}>
      {shown.map((member, i) => (
        <span key={`${member}-${i}`} className="badge badge-neutral">{member}</span>
      ))}
      {extra > 0 && (
        <button type="button" className="btn" aria-expanded={open} onClick={() => setOpen((v) => !v)}>
          {open ? 'Show less' : `+${extra} more`}
        </button>
      )}
    </div>
  );
}

function TeamCard({ team }: { team: WsTeam }) {
  const members = Array.isArray(team.members) ? team.members : [];
  const signals = Array.isArray(team.signals) ? team.signals : [];
  return (
    <article className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
      <div style={{ display: 'flex', justifyContent: 'space-between', gap: 8, flexWrap: 'wrap' }}>
        <h3 style={{ margin: 0, fontSize: 16, color: 'var(--ink)' }}>{team.name}</h3>
        <span className="badge badge-info">{team.kind || 'team'} · {team.member_count || members.length}</span>
      </div>
      <MemberChips members={members} />
      {signals.length > 0 && (
        <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6 }}>
          {signals.map((signal) => (
            <span key={signal} className="badge badge-brand">{signal}</span>
          ))}
        </div>
      )}
      {team.suggestion && <p style={{ margin: 0, color: 'var(--ink)', lineHeight: 1.5 }}>{team.suggestion}</p>}
    </article>
  );
}

function berlin(raw: string | null): string {
  if (!raw) return '';
  const date = new Date(raw);
  if (Number.isNaN(date.getTime())) return raw;
  const formatted = new Intl.DateTimeFormat('en-GB', {
    timeZone: 'Europe/Berlin', dateStyle: 'medium', timeStyle: 'short',
  }).format(date);
  return `${formatted} Berlin`;
}

export function TeamsSnapshotTab({ snapshot, syncedAt }: Props) {
  const teams = snapshot?.teams ?? [];
  if (!snapshot || teams.length === 0) {
    return (
      <div className="card card-pad" style={{ color: 'var(--ink-secondary)', lineHeight: 1.5 }}>
        No directory snapshot yet. An owner syncs the workspace picture, then emergent teams show up here.
      </div>
    );
  }
  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
      <p style={{ margin: 0, color: 'var(--ink-secondary)', fontSize: 13.5 }}>
        {snapshot.org_name || 'Organisation'}{snapshot.domain ? ` · ${snapshot.domain}` : ''}
        {syncedAt ? ` · synced ${berlin(syncedAt)}` : ''}
      </p>
      {teams.map((team, i) => (
        <TeamCard key={`${team.name}-${i}`} team={team} />
      ))}
    </div>
  );
}
