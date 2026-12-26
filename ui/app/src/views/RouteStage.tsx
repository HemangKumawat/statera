import { Suspense } from 'react';
import type { AppRoute, AuthSession, BootstrapPayload, UxMode } from '../types';
import type { ViewportProfile } from '../layout/useViewportProfile';
import { ViewErrorBoundary } from '../components/ViewErrorBoundary';
import {
  AccountingView, AppStoreView, BanquetView, ContactsView, DecisionInboxView, DocumentsView, EdgeOpsView, ForgeView,
  InboxView, InventoryView, MarketingView, MeetingsView, NgoHomeView, NgoView, OverviewView, PipelineView, PosView,
  COMMUNITY_VOLUNTEER_ROUTES, CommunityHomeView, ProjectsView, PromptCommonsView, ScienceLabView, SignView, SupportView, TeamView, TrustView, UpgradesView, WorkspaceStudioView,
  isCommunityChapterProfile, isGenericNgoProfile,
} from '../routes';

export const ViewSkeleton = () => (
  <div className="kpi-grid">
    <div className="skeleton col-6" style={{ height: 180 }} /><div className="skeleton col-6" style={{ height: 180 }} />
    <div className="skeleton col-12" style={{ height: 340 }} />
  </div>
);

interface BanquetDraft {
  title: string;
  contactName: string;
  contactId?: number;
  opportunityId?: number;
}

interface Props {
  data: BootstrapPayload;
  session: AuthSession;
  viewport: ViewportProfile;
  surfaceSyncTick: number;
  syncLocked: boolean;
  reorganiseMode: boolean;
  onToggleReorganise?: () => void;
  uxMode: UxMode;
  selectedVenue: string;
  fiscalMode: string;
  effectiveRoute: AppRoute;
  focusRecord: { route: AppRoute; id: number } | null;
  onClearFocus: () => void;
  banquetDraft: BanquetDraft | null;
  onScheduleHall: (draft: BanquetDraft) => void;
  onClearPrefill: () => void;
  tabHint: { route: AppRoute; tab: string } | null;
  simplifiedVolunteer?: boolean;
  volunteerPreview?: boolean;
  onToggleVolunteerPreview?: () => void;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
  onNavigate: (route: AppRoute) => void;
  onJump: (route: AppRoute, tab?: string) => void;
}

export function RouteStage(p: Props) {
  const focus = (route: AppRoute) => (p.focusRecord?.route === route ? p.focusRecord.id : null);
  const isChapterHome = isCommunityChapterProfile(p.data.modules?.active_profile);
  const isNgoHome = isGenericNgoProfile(p.data.modules?.active_profile);
  const volunteerBlocked = Boolean(p.simplifiedVolunteer) && !COMMUNITY_VOLUNTEER_ROUTES.includes(p.effectiveRoute);
  return (
    <ViewErrorBoundary resetKey={`${p.session.active_company_id}:${p.effectiveRoute}`}>
      <div key={p.effectiveRoute} className="organic-stage">
        <Suspense fallback={<ViewSkeleton />}>
          {volunteerBlocked ? (
            <section className="card card-pad calm-touch" style={{ display: 'flex', flexDirection: 'column', gap: 10, maxWidth: 560 }}>
              <h2 style={{ margin: 0, fontSize: 18, color: 'var(--ink)' }}>Managed by Workspace Admins</h2>
              <p style={{ margin: 0, color: 'var(--ink-secondary)', lineHeight: 1.55 }}>
                This accounting or system section is reserved for Workspace Admins so your member workspace stays calm and clutter-free.
              </p>
              <div>
                <button type="button" className="btn btn-primary" onClick={() => p.onNavigate('overview')}>
                  Back to Home & My Perks
                </button>
              </div>
            </section>
          ) : (
            <>
              {p.effectiveRoute === 'overview' && (
                isChapterHome ? (
                  <CommunityHomeView
                    data={p.data}
                    session={p.session}
                    volunteerPreview={Boolean(p.volunteerPreview)}
                    onToggleVolunteerPreview={() => p.onToggleVolunteerPreview?.()}
                    onNavigate={p.onNavigate}
                  />
                ) : isNgoHome ? (
                  <NgoHomeView data={p.data} session={p.session} onNavigate={p.onNavigate} />
                ) : (
                  <OverviewView data={p.data} session={p.session} viewport={p.viewport} surfaceSyncTick={p.surfaceSyncTick} syncLocked={p.syncLocked} reorganiseMode={p.reorganiseMode} onToggleReorganise={p.onToggleReorganise} uxMode={p.uxMode} selectedVenue={p.selectedVenue} onNavigate={p.onNavigate} onJump={p.onJump} onRefresh={p.onRefresh} onNotify={p.onNotify} />
                )
              )}
          {p.effectiveRoute === 'inbox' && <InboxView data={p.data} onRefresh={p.onRefresh} onNotify={p.onNotify} onNavigate={p.onNavigate} />}
          {p.effectiveRoute === 'decisions' && <DecisionInboxView fiscalMode={p.data.fiscal_mode} onRefresh={p.onRefresh} onNotify={p.onNotify} isOwner={p.session.role === 'owner'} currentRole={p.session.role} />}
          {p.effectiveRoute === 'meetings' && <MeetingsView fiscalMode={p.data.fiscal_mode} onRefresh={p.onRefresh} onNotify={p.onNotify} />}
          {p.effectiveRoute === 'support' && <SupportView fiscalMode={p.data.fiscal_mode} onNotify={p.onNotify} />}
          {p.effectiveRoute === 'pipeline' && <PipelineView data={p.data} focusId={focus('pipeline')} onClearFocus={p.onClearFocus} onScheduleHall={p.onScheduleHall} onRefresh={p.onRefresh} onNotify={p.onNotify} onNavigate={p.onNavigate} />}
          {p.effectiveRoute === 'banquet' && <BanquetView data={p.data} selectedVenue={p.selectedVenue} focusId={focus('banquet')} onClearFocus={p.onClearFocus} prefillDraft={p.banquetDraft} onClearPrefill={p.onClearPrefill} onRefresh={p.onRefresh} onNotify={p.onNotify} />}
          {p.effectiveRoute === 'documents' && <DocumentsView data={p.data} focusId={focus('documents')} onClearFocus={p.onClearFocus} onRefresh={p.onRefresh} onNotify={p.onNotify} />}
          {p.effectiveRoute === 'accounting' && <AccountingView data={p.data} onRefresh={p.onRefresh} onNotify={p.onNotify} />}
          {p.effectiveRoute === 'pos' && <PosView data={p.data} selectedVenue={p.selectedVenue} initialTab={p.tabHint?.route === 'pos' ? p.tabHint.tab : undefined} onRefresh={p.onRefresh} onNotify={p.onNotify} />}
          {p.effectiveRoute === 'inventory' && <InventoryView data={p.data} onRefresh={p.onRefresh} onNotify={p.onNotify} />}
          {p.effectiveRoute === 'projects' && <ProjectsView data={p.data} selectedVenue={p.selectedVenue} onRefresh={p.onRefresh} onNotify={p.onNotify} />}
          {p.effectiveRoute === 'contacts' && <ContactsView data={p.data} focusId={focus('contacts')} onClearFocus={p.onClearFocus} onRefresh={p.onRefresh} onNotify={p.onNotify} />}
          {p.effectiveRoute === 'sign' && <SignView data={p.data} onRefresh={p.onRefresh} onNotify={p.onNotify} />}
          {p.effectiveRoute === 'marketing' && <MarketingView data={p.data} initialTab={p.tabHint?.route === 'marketing' ? p.tabHint.tab : undefined} reorganiseMode={p.reorganiseMode} onRefresh={p.onRefresh} onNotify={p.onNotify} />}
          {p.effectiveRoute === 'ngo' && <NgoView enabledModules={p.data.modules?.enabled_ids} fiscalMode={p.fiscalMode} onNotify={p.onNotify} />}
          {p.effectiveRoute === 'workspace' && <WorkspaceStudioView onRefresh={p.onRefresh} onNotify={p.onNotify} isOwner={p.session.role === 'owner'} currentRole={p.session.role} actorEmail={p.session.user_email} />}
          {p.effectiveRoute === 'prompts' && <PromptCommonsView session={p.session} onRefresh={p.onRefresh} onNotify={p.onNotify} />}
          {p.effectiveRoute === 'upgrades' && <UpgradesView session={p.session} onRefresh={p.onRefresh} onNotify={p.onNotify} />}
          {p.effectiveRoute === 'edge' && <EdgeOpsView data={p.data} activeRole={p.session.role} reorganiseMode={p.reorganiseMode} onNotify={p.onNotify} />}
          {p.effectiveRoute === 'science' && <ScienceLabView reorganiseMode={p.reorganiseMode} onNotify={p.onNotify} />}
          {p.effectiveRoute === 'forge' && <ForgeView onNotify={p.onNotify} />}
          {p.effectiveRoute === 'team' && <TeamView data={p.data} selectedVenue={p.selectedVenue} onRefresh={p.onRefresh} onNotify={p.onNotify} />}
          {p.effectiveRoute === 'apps' && <AppStoreView data={p.data} activeRole={p.session.role} onNavigate={p.onNavigate} onRefresh={p.onRefresh} onNotify={p.onNotify} />}
              {p.effectiveRoute === 'trust' && <TrustView data={p.data} activeRole={p.session.role} uxMode={p.uxMode} initialTab={p.tabHint?.route === 'trust' ? p.tabHint.tab : undefined} reorganiseMode={p.reorganiseMode} onNavigate={p.onNavigate} onRefresh={p.onRefresh} onNotify={p.onNotify} />}
            </>
          )}
        </Suspense>
      </div>
    </ViewErrorBoundary>
  );
}
