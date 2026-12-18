import { useEffect, useState } from 'react';
import {
  BookOpen, CalendarDays, CheckSquare, Compass, Cpu, ExternalLink, Eye,
  FolderOpen, GitPullRequest, Globe, Mic, ShieldCheck, Store, Terminal, Users, Video,
} from 'lucide-react';
import type { LucideIcon } from 'lucide-react';
import type {
  AppRoute, AuthSession, BootstrapPayload, DecisionInboxPayload, WorkspaceOverviewPayload,
} from '../types';
import { getJson } from '../api';

interface GooglePerk {
  id: string;
  name: string;
  tag: string;
  summary: string;
  url: string;
  Icon: LucideIcon;
}

const GOOGLE_NGO_PERKS: readonly GooglePerk[] = [
  {
    id: 'gemini',
    name: 'Google Gemini',
    tag: 'Private Org AI',
    summary: 'Your included workspace AI assistant — zero training on organization documents or chats.',
    url: 'https://gemini.google.com/',
    Icon: Compass,
  },
  {
    id: 'notebooklm',
    name: 'NotebookLM',
    tag: 'Private Study & SOPs',
    summary: 'Upload course handbooks, event guides, or transcripts for private Q&A and audio summaries.',
    url: 'https://notebooklm.google.com/',
    Icon: BookOpen,
  },
  {
    id: 'drive',
    name: 'Google Drive (100 TB)',
    tag: 'Shared Drives Pool',
    summary: 'Save team templates and flyers inside Shared Drives so files stay with the team when volunteers rotate.',
    url: 'https://drive.google.com/',
    Icon: FolderOpen,
  },
  {
    id: 'meet',
    name: 'Google Meet',
    tag: 'Up to 100 People',
    summary: 'Run chapter syncs and teacher meetings directly from your organization account.',
    url: 'https://meet.google.com/',
    Icon: Video,
  },
  {
    id: 'calendar',
    name: 'Google Calendar',
    tag: 'Booking Schedules',
    summary: 'Coordinate city courses, hall bookings, and volunteer onboarding slots in one shared calendar.',
    url: 'https://calendar.google.com/',
    Icon: CalendarDays,
  },
  {
    id: 'groups',
    name: 'Google Groups',
    tag: 'Team Mailing Lists',
    summary: 'Join city and project mailing lists so one address reaches the whole working group.',
    url: 'https://groups.google.com/',
    Icon: Users,
  },
  {
    id: 'ad-grants',
    name: 'Google Ad Grants',
    tag: '$10k/mo Free Reach',
    summary: 'Channel free Google Search visibility toward local German programs without spending donations.',
    url: 'https://ads.google.com/',
    Icon: Globe,
  },
  {
    id: 'youtube',
    name: 'YouTube Nonprofit',
    tag: 'Outreach Channels',
    summary: 'Share verified course intros, city highlights, and nonprofit campaign links directly on video.',
    url: 'https://studio.youtube.com/',
    Icon: Video,
  },
];

interface Props {
  data: BootstrapPayload;
  session: AuthSession;
  volunteerPreview: boolean;
  onToggleVolunteerPreview: () => void;
  onNavigate: (route: AppRoute) => void;
}

function firstNameFromEmail(email: string): string {
  const local = (email.split('@')[0] ?? '').replace(/[._-]+/g, ' ').trim();
  const first = local.split(' ')[0] ?? '';
  if (!first) return 'Sevak';
  return first.charAt(0).toUpperCase() + first.slice(1);
}

export function SevaHomeView({
  data, session, volunteerPreview, onToggleVolunteerPreview, onNavigate,
}: Props) {
  const [ws, setWs] = useState<WorkspaceOverviewPayload | null>(null);
  const [di, setDi] = useState<DecisionInboxPayload | null>(null);

  useEffect(() => {
    let alive = true;
    void getJson<WorkspaceOverviewPayload>('/api/v3/workspace-studio/overview')
      .then((res) => { if (alive) setWs(res); })
      .catch(() => { /* workspace-studio optional */ });
    void getJson<DecisionInboxPayload>('/api/v3/decisions/inbox')
      .then((res) => { if (alive) setDi(res); })
      .catch(() => { /* decision-inbox optional */ });
    return () => { alive = false; };
  }, [session.active_company_id]);

  const isRealAdmin = session.role === 'owner';
  const showAdminLinks = isRealAdmin && !volunteerPreview;
  const tasks = data.project_tasks ?? [];
  const activeTasks = tasks.filter((t) => t.stage !== 'done');
  const featuredTasks = activeTasks.slice(0, 5);
  const toolCount = ws?.tools?.length ?? 28;
  const pickedTools = (ws?.tools ?? []).filter((t) =>
    ['tool-canva-nonprofits', 'tool-claude-nonprofits', 'tool-stifter-helfen', 'oss-listmonk'].includes(t.id)
  );
  const featuredTools = pickedTools.length > 0 ? pickedTools : (ws?.tools ?? []).slice(0, 4);
  const nowDecisions = di?.counts?.now ?? 0;
  const firstName = firstNameFromEmail(session.user_email);

  return (
    <div className="calm-touch" style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      <section className="card card-pad" style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 12, flexWrap: 'wrap' }}>
        <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
          <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
            <h2 style={{ margin: 0, fontSize: 20, color: 'var(--ink)' }}>{firstName}&rsquo;s Seva Hub</h2>
            <span className="badge badge-ok">{showAdminLinks ? 'Workspace Admin' : 'Volunteer Workspace'}</span>
          </div>
          <p style={{ margin: 0, color: 'var(--ink-secondary)', fontSize: 14, lineHeight: 1.5 }}>
            Your {data.company.name} Google Nonprofit perks, active team tools, and live Seva ideas in one calm place.
          </p>
        </div>
        <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
          <button type="button" className="btn btn-primary" onClick={() => onNavigate('workspace')}>
            <Compass size={15} /> Open All {toolCount} Tools
          </button>
          {isRealAdmin && (
            <button type="button" className="btn" aria-pressed={volunteerPreview} onClick={onToggleVolunteerPreview}>
              <Eye size={15} /> {volunteerPreview ? 'Exit Volunteer Preview' : 'Preview Volunteer View'}
            </button>
          )}
        </div>
      </section>

      <section style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'baseline', gap: 8, flexWrap: 'wrap' }}>
          <h3 style={{ margin: 0, fontSize: 16, color: 'var(--ink)' }}>Included Free with Your Organization Google Account</h3>
          <span style={{ fontSize: 13, color: 'var(--ink-secondary)' }}>Already unlocked with your organization workspace sign-in</span>
        </div>
        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(250px, 1fr))', gap: 12 }}>
          {GOOGLE_NGO_PERKS.map((perk) => (
            <a
              key={perk.id}
              href={perk.url}
              target="_blank"
              rel="noopener noreferrer"
              className="card card-pad"
              style={{ display: 'flex', flexDirection: 'column', justifyContent: 'space-between', gap: 8, textDecoration: 'none', color: 'inherit' }}
            >
              <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: 7, fontWeight: 600, fontSize: 14.5, color: 'var(--ink)' }}>
                    <perk.Icon size={16} /> {perk.name}
                  </span>
                  <span className="badge badge-brand">{perk.tag}</span>
                </div>
                <p style={{ margin: 0, fontSize: 13.5, color: 'var(--ink-secondary)', lineHeight: 1.45 }}>{perk.summary}</p>
              </div>
              <span style={{ display: 'inline-flex', alignItems: 'center', gap: 5, fontSize: 13, fontWeight: 500, color: 'var(--accent)' }}>
                Open in Google <ExternalLink size={13} />
              </span>
            </a>
          ))}
        </div>
      </section>

      <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(300px, 1fr))', gap: 14 }}>
        <section className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
            <h3 style={{ margin: 0, fontSize: 16, color: 'var(--ink)' }}>Sankalpas & Live Ideas</h3>
            <span className="badge badge-info">{activeTasks.length} open of {tasks.length}</span>
          </div>
          {featuredTasks.length === 0 ? (
            <p style={{ margin: 0, color: 'var(--ink-secondary)', fontSize: 13.5 }}>All current Seva cards are completed.</p>
          ) : (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
              {featuredTasks.map((task) => (
                <div key={task.id} style={{ display: 'flex', justifyContent: 'space-between', gap: 8, padding: '8px 10px', borderRadius: 8, background: 'var(--surface-2)' }}>
                  <span style={{ fontSize: 13.5, color: 'var(--ink)' }}>{task.title}</span>
                  <span className="badge badge-neutral" style={{ flexShrink: 0 }}>{task.stage.replace('_', ' ')}</span>
                </div>
              ))}
            </div>
          )}
          <div>
            <button type="button" className="btn" onClick={() => onNavigate('projects')}>
              <CheckSquare size={14} /> View All {tasks.length} Seva Cards
            </button>
          </div>
        </section>

        <section className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
            <h3 style={{ margin: 0, fontSize: 16, color: 'var(--ink)' }}>Nonprofit Tools & Decisions</h3>
            <span className="badge badge-ok">{nowDecisions} waiting now</span>
          </div>
          {featuredTools.length > 0 && (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
              {featuredTools.map((tool) => (
                <div key={tool.id} style={{ display: 'flex', justifyContent: 'space-between', gap: 8, padding: '8px 10px', borderRadius: 8, background: 'var(--surface-2)' }}>
                  <div>
                    <div style={{ fontSize: 13.5, fontWeight: 600, color: 'var(--ink)' }}>{tool.name}</div>
                    <div style={{ fontSize: 12.5, color: 'var(--ink-secondary)' }}>{tool.cost}</div>
                  </div>
                  <span className="badge badge-brand" style={{ alignSelf: 'center', flexShrink: 0 }}>
                    {tool.stewards.length > 0 ? tool.stewards[0].name : 'Steward open'}
                  </span>
                </div>
              ))}
            </div>
          )}
          <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
            <button type="button" className="btn" onClick={() => onNavigate('prompts')}>
              <Cpu size={14} /> Send a Mega-Prompt or Share Spare Credits
            </button>
            <button type="button" className="btn" onClick={() => onNavigate('upgrades')}>
              <GitPullRequest size={14} /> Push an Upgrade via GitHub
            </button>
            <button type="button" className="btn" onClick={() => onNavigate('apps')}>
              <Store size={14} /> Browse Plugin Store
            </button>
            <button type="button" className="btn btn-primary" onClick={() => onNavigate('decisions')}>
              <ShieldCheck size={14} /> Open Decision Inbox
            </button>
            <button type="button" className="btn" onClick={() => onNavigate('meetings')}>
              <Mic size={14} /> Meetings & Promises
            </button>
            {showAdminLinks && (
              <button type="button" className="btn" onClick={() => onNavigate('ngo')}>
                NGO Hub (SKR42 & Grants)
              </button>
            )}
          </div>
          {!showAdminLinks && (
            <p style={{ margin: 0, fontSize: 12.5, color: 'var(--ink-secondary)', lineHeight: 1.45 }}>
              Showing your simplified member workspace with zero accounting clutter. Need an organization setting or steward approval changed? Reach out to a Workspace Admin.
            </p>
          )}
        </section>
      </div>

      <section className="card card-pad" style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 12, flexWrap: 'wrap' }}>
        <div style={{ display: 'flex', flexDirection: 'column', gap: 4, maxWidth: 680 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
            <Terminal size={15} />
            <strong style={{ fontSize: 15, color: 'var(--ink)' }}>Build &amp; Improve Seva Hub with Your AI Agent</strong>
            <span className="badge badge-ok">67 Live MCP Tools</span>
          </div>
          <p style={{ margin: 0, fontSize: 13, color: 'var(--ink-secondary)', lineHeight: 1.5 }}>
            Open any project card in <strong>Sankalpas &amp; Live Ideas</strong> or any plugin in the <strong>Plugin Store</strong> to hand it directly to Claude Code, Antigravity, Cursor, or Grok, keep your work in a private GitHub repo, and push it for Workspace Admin consolidation.
          </p>
        </div>
        <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
          <a href="/agent-build-guide.md" target="_blank" rel="noreferrer" className="btn btn-sm">
            <ExternalLink size={13} /> Rust &amp; Agent Build Guide
          </a>
          <a href="/llms.txt" target="_blank" rel="noreferrer" className="btn btn-sm">
            <ExternalLink size={13} /> /llms.txt
          </a>
          <button type="button" className="btn btn-sm btn-primary" onClick={() => onNavigate('projects')}>
            <Terminal size={13} /> Open Project Cards
          </button>
        </div>
      </section>
    </div>
  );
}
