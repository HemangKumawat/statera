import { BookOpen, CheckSquare, CreditCard, FileText, HeartHandshake, Inbox, Store, Users } from 'lucide-react';
import type { AppRoute, AuthSession, BootstrapPayload } from '../types';
import { fmtEur } from '../api';
import { WorkspaceGateStrip } from '../components/WorkspaceGateStrip';

interface Props {
  data: BootstrapPayload;
  session: AuthSession;
  onNavigate: (route: AppRoute) => void;
}

export function NgoHomeView({ data, session, onNavigate }: Props) {
  const allowed = data.modules?.allowed_routes;
  const canNav = (r: AppRoute) => !allowed || allowed.includes(r);
  const openTasks = (data.project_tasks ?? []).filter((t) => t.stage !== 'done');
  const memberRole = session.role;

  return (
    <div className="calm-touch" style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      <section className="card card-pad" style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 12, flexWrap: 'wrap' }}>
        <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
          <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
            <h2 style={{ margin: 0, fontSize: 20, color: 'var(--ink)' }}>{data.company.name}</h2>
            <span className="badge badge-ok">{memberRole}</span>
          </div>
          <p style={{ margin: 0, color: 'var(--ink-secondary)', fontSize: 13.5, lineHeight: 1.5 }}>
            Your nonprofit workspace for SKR42 funds, donation receipts, grants, programs, and team coordination.
          </p>
        </div>
        <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
          {canNav('ngo') && (
            <button type="button" className="btn btn-primary" onClick={() => onNavigate('ngo')}>
              <HeartHandshake size={15} /> Open NGO Hub
            </button>
          )}
          {canNav('apps') && (
            <button type="button" className="btn" onClick={() => onNavigate('apps')}>
              <Store size={15} /> App Store
            </button>
          )}
        </div>
      </section>

      <WorkspaceGateStrip data={data} mode="overview" onNavigate={canNav('documents') ? onNavigate : undefined} />

      <div className="kpi-grid">
        {canNav('accounting') && (
          <button type="button" className="card card-pad col-3" style={{ textAlign: 'start', cursor: 'pointer' }} onClick={() => onNavigate('accounting')}>
            <div className="kpi-label">Posted Ledger Funds</div>
            <div className="kpi-value num">{fmtEur(data.core_posted_revenue_minor ?? data.roas?.total_posted_revenue_minor ?? 0)}</div>
            <div className="kpi-sub">{data.kpis.unmatched_bank_count} bank items to reconcile</div>
          </button>
        )}
        {canNav('inbox') && (
          <button type="button" className="card card-pad col-3" style={{ textAlign: 'start', cursor: 'pointer' }} onClick={() => onNavigate('inbox')}>
            <div className="kpi-label">Inbox Threads</div>
            <div className="kpi-value num">{data.kpis.inbox_count}</div>
            <div className="kpi-sub">Member, donor &amp; grant correspondence</div>
          </button>
        )}
        {canNav('projects') && (
          <button type="button" className="card card-pad col-3" style={{ textAlign: 'start', cursor: 'pointer' }} onClick={() => onNavigate('projects')}>
            <div className="kpi-label">Active Programs</div>
            <div className="kpi-value num">{openTasks.length}</div>
            <div className="kpi-sub">of {data.project_tasks.length} tracked initiatives</div>
          </button>
        )}
        {canNav('documents') && (
          <button type="button" className="card card-pad col-3" style={{ textAlign: 'start', cursor: 'pointer' }} onClick={() => onNavigate('documents')}>
            <div className="kpi-label">Archived Receipts</div>
            <div className="kpi-value num">{data.documents.length}</div>
            <div className="kpi-sub">GoBD receipts &amp; tax advisor files</div>
          </button>
        )}
      </div>

      <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(290px, 1fr))', gap: 14 }}>
        <section className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
            <h3 style={{ margin: 0, fontSize: 15.5, color: 'var(--ink)' }}>Quick Workspace Actions</h3>
          </div>
          <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
            {canNav('ngo') && <button type="button" className="btn btn-sm btn-primary" onClick={() => onNavigate('ngo')}><HeartHandshake size={14} /> Funds, Grants &amp; Courses</button>}
            {canNav('accounting') && <button type="button" className="btn btn-sm" onClick={() => onNavigate('accounting')}><CreditCard size={14} /> SKR42 Books &amp; Bank</button>}
            {canNav('inbox') && <button type="button" className="btn btn-sm" onClick={() => onNavigate('inbox')}><Inbox size={14} /> Open Inbox</button>}
            {canNav('contacts') && <button type="button" className="btn btn-sm" onClick={() => onNavigate('contacts')}><Users size={14} /> Members &amp; Donors</button>}
            {canNav('documents') && <button type="button" className="btn btn-sm" onClick={() => onNavigate('documents')}><FileText size={14} /> Receipts &amp; Archive</button>}
            {canNav('team') && <button type="button" className="btn btn-sm" onClick={() => onNavigate('team')}><BookOpen size={14} /> Volunteers &amp; Shifts</button>}
          </div>
        </section>

        <section className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
            <h3 style={{ margin: 0, fontSize: 15.5, color: 'var(--ink)' }}>Open Programs &amp; Tasks</h3>
            <span className="badge badge-info">{openTasks.length} open</span>
          </div>
          {openTasks.length === 0 ? (
            <p style={{ margin: 0, fontSize: 13, color: 'var(--ink-muted)' }}>No open tasks right now.</p>
          ) : (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 7 }}>
              {openTasks.slice(0, 5).map((task) => (
                <div key={task.id} style={{ display: 'flex', justifyContent: 'space-between', gap: 8, padding: '7px 10px', borderRadius: 8, background: 'var(--surface-2)' }}>
                  <span style={{ fontSize: 13, color: 'var(--ink)' }}>{task.title}</span>
                  <span className="badge badge-neutral" style={{ flexShrink: 0 }}>{task.stage.replace('_', ' ')}</span>
                </div>
              ))}
            </div>
          )}
          {canNav('projects') && (
            <div>
              <button type="button" className="btn btn-sm" onClick={() => onNavigate('projects')}>
                <CheckSquare size={14} /> Open Programs Board
              </button>
            </div>
          )}
        </section>
      </div>
    </div>
  );
}
