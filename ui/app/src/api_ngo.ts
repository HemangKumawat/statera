/** Typed REST client (`credentials: 'same-origin'`) for Statera Deep NGO OS (`/api/v3/ngo/*`). */
import { broadcastChange, handle401 } from './api';
import {
  SyncOfflineError,
  assertSyncWritable,
  markSyncAlive,
  verifyConnectionOrLock,
} from './sync/syncGuard';

export type NgoSphere = 'ideell' | 'vermoegensverwaltung' | 'zweckbetrieb' | 'wirtschaftlich';
export type StipendKind = 'ehrenamt_26a' | 'uebungsleiter_26';

export interface NgoOverview {
  donations_total_cents: number; donations_count: number;
  grants_budget_cents: number; grants_spent_cents: number;
  active_members: number; courses_count: number; zpp_packets_issued: number; partner_checkins_count: number;
  chapters_count: number; outreach_orgs_count: number;
  social_channels_count: number; stale_banners_count: number; promo_drops_count: number; target_groups_count: number;
  pending_media_approvals: number; verified_quotes_count: number; aeo_held_count: number;
  watch_items_count: number; legal_reviews_open: number; field_devices_outage: number;
}

export interface NgoDonation {
  id: number; donor_name: string; donor_email: string; sphere: NgoSphere;
  amount_cents: number; receipt_kind: string; receipt_number: string; purpose: string; paid_at: string; created_at: string;
}

export interface NgoGrant {
  id: number; title: string; funder: string; sphere: NgoSphere; restricted: boolean;
  budget_cents: number; spent_cents: number; cofunding_cents: number; deadline_date: string; status: string;
}

export interface NgoMember {
  id: number; full_name: string; email: string; tier: string;
  annual_dues_cents: number; included_course_credits: number; used_course_credits: number; active: boolean;
}

export interface NgoStipend {
  id: number; volunteer_name: string; kind: StipendKind; tax_year: number;
  amount_cents: number; ytd_after_cents: number; annual_cap_cents: number; note: string;
}

export interface NgoCourse {
  id: number; title: string; track_level: string; zpp_course_id: string; zpp_certified: boolean;
  primary_teacher: string; fallback_teacher: string; total_units: number; fee_cents: number; starts_at: string;
}

export interface NgoZppPacket {
  id: number; course_id: number; zpp_course_id: string; participant_name: string;
  insurer_name: string; paid_fee_cents: number; paid_receipt_ref: string;
  attended_units: number; total_units: number; packet_number: string; issued_at: string;
}

export interface NgoPartnerCheckin {
  id: number; course_id: number; partner_network: string; member_external_id: string;
  member_name: string; status: string; payout_cents: number; checked_in_at: string;
}

export interface NgoChapter {
  id: number; name: string; city: string; chapter_kind: string;
  lead_name: string; lead_email: string; active_volunteers: number; last_touched_at: string;
}

export interface NgoOutreachOrg {
  id: number; name: string; category: string; city: string; contact_name: string;
  contact_email: string; dsgvo_opt_in: boolean; stage: string; notes: string; normalized_contact: string;
}

export interface DedupeCheckResult {
  normalized_key: string; existing_matches: string[];
}

export interface NgoSocialChannel {
  id: number; platform: string; handle: string; owner_name: string; owner_contact: string;
  api_supported: boolean; auto_approved: boolean; require_bilingual_de_en: boolean;
  active_banner_label: string; banner_event_end_day: number;
}

export interface NgoPromoDrop {
  id: number; event_title: string; event_date: string; visual_url: string;
  registration_url: string; copy_de: string; copy_en: string; created_by: string; created_at: string;
}

export interface NgoSocialDispatch {
  id?: number; drop_id: number; channel_id: number; platform: string; handle: string;
  owner_name: string; owner_contact: string; outcome: string; action_message: string;
}

export interface PromoFanoutResult {
  drop_id?: number; dispatches: NgoSocialDispatch[];
}

export interface NgoTargetGroup {
  id: number; name: string; platform: string; city: string; language: string;
  url: string; min_cooldown_days: number; posting_permitted: boolean; active: boolean;
}

export interface BannerAuditRow {
  channel_id: number; platform: string; handle: string; owner_name: string;
  active_banner_label: string; banner_event_end_day: number; freshness: string;
}

export interface AdGrantsPacing {
  monthly_budget_cents: number; spent_cents: number; expected_spent_cents: number;
  utilization_pct: number; pacing_status: string; learning_guard_active: boolean;
}

export interface NgoAdGrant {
  id: number; name: string; tier: string; monthly_budget_cents: number; spent_cents: number;
  day_of_month: number; days_in_month: number; campaign_age_days: number;
  dsgvo_consent_ok: boolean; pacing: AdGrantsPacing;
}

export interface NgoMediaApproval {
  id: number; channel: string; title: string; payload_text: string;
  content_hash: string; approved_hash: string; human_approved: boolean; approved_by: string;
  quoted_cost_cents: number; budget_cap_cents: number; language: string; status: string;
}

export interface NgoVerifiedQuote {
  id: number; author: string; source_title: string; source_ref: string; quote_text: string; language: string;
}

export interface VerifyQuoteResult {
  status: string; exit_code: number; publish_allowed: boolean; matched_sources: string[];
}

export interface NgoAeoArticle {
  id: number; slug: string; title: string; language: string; body_markdown: string;
  touches_clinical: boolean; human_reviewed: boolean; has_helpline_box: boolean; publish_outcome: string;
}

export interface NgoWatchItem {
  id: number; source: string; title: string; url: string;
  sentiment_side: string; urgent_votes: number; alert_outcome: string; created_at: string;
}

export interface NgoLegalReview {
  id: number; title: string; jurisdiction: string; risk_findings: string;
  compliance_status: string; specialist_notes: string;
}

export interface NgoFieldDevice {
  id: number; device_name: string; device_kind: string; location: string;
  last_heartbeat_epoch_secs: number; stale_threshold_secs: number; health: string; updated_at: string;
}

export interface LineageMetric {
  key: string; label: string; value: number; source_table: string; source_query: string;
}

export interface NgoBoardReport {
  period_label: string; outcome: string; total_metrics: number;
  ungrounded_metrics: number; metrics: LineageMetric[];
}

export function todayYmdInt(): number {
  const d = new Date();
  return d.getFullYear() * 10000 + (d.getMonth() + 1) * 100 + d.getDate();
}

export function ngoOutcomeBadge(outcome: string): string {
  const s = outcome.toLowerCase();
  if (
    s === 'allow' || s === 'issue' || s === 'publish' || s === 'present' || s === 'current'
    || s === 'healthy' || s === 'on_track' || s === 'render' || s === 'auto_publish_api'
    || s === 'allow_share' || s === 'send' || s === 'simplified_proof' || s === 'formal10b_receipt'
    || s === 'approved' || s === 'published' || s === 'active' || s === 'closed'
  ) return 'badge-ok';
  if (
    s.includes('ping_owner') || s === 'learning_hold' || s === 'near_match_requote'
    || s.startsWith('hold_') || s.startsWith('suppress_') || s === 'under_pacing'
    || s === 'pending' || s === 'open'
  ) return 'badge-warn';
  if (
    s.startsWith('deny_') || s.startsWith('refuse_') || s === 'unverified_remove'
    || s === 'stale_needs_swap' || s === 'outage_alert' || s === 'over_pacing'
  ) return 'badge-danger';
  return 'badge-info';
}

async function ngoReq<T>(url: string, init?: RequestInit): Promise<T> {
  const isWrite = Boolean(init?.method && init.method.toUpperCase() !== 'GET');
  if (isWrite) assertSyncWritable();
  let res: Response;
  try {
    res = await fetch(url, { credentials: 'same-origin', ...init });
  } catch (err) {
    if (init?.signal?.aborted || (err instanceof DOMException && err.name === 'AbortError')) throw err;
    void verifyConnectionOrLock();
    throw new SyncOfflineError();
  }
  if (res.status === 401) handle401();
  if (res.status < 500) markSyncAlive();
  else if (res.status >= 502) void verifyConnectionOrLock();
  const data = (await res.json().catch(() => ({}))) as Record<string, unknown>;
  if (!res.ok || data.ok === false) {
    throw new Error(String(data.error ?? data.reason ?? `NGO API error (${res.status})`));
  }
  if (isWrite) broadcastChange();
  return data as T;
}

const ngoGet = <T>(url: string) => ngoReq<T>(url);
const ngoList = <T>(url: string) => ngoReq<{ ok: boolean; items?: T[] }>(url).then((r) => r.items ?? []);
const ngoPost = <T>(url: string, body: unknown = {}) =>
  ngoReq<T>(url, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });

export const fetchNgoOverview = () => ngoGet<{ ok: boolean; overview: NgoOverview }>('/api/v3/ngo/overview').then((r) => r.overview);
export const listDonations = () => ngoList<NgoDonation>('/api/v3/ngo/donations');
export const createDonation = (b: { donor_name: string; donor_email?: string; sphere: NgoSphere; amount_cents: number; purpose?: string }) => ngoPost<{ ok: boolean; item: NgoDonation }>('/api/v3/ngo/donations', b);
export const listGrants = () => ngoList<NgoGrant>('/api/v3/ngo/grants');
export const createGrant = (b: { title: string; funder: string; sphere: NgoSphere; restricted: boolean; budget_cents: number; deadline_date?: string }) => ngoPost<{ ok: boolean; item: NgoGrant }>('/api/v3/ngo/grants', b);
export const spendGrant = (id: number, b: { spend_sphere: NgoSphere; amount_cents: number; description?: string }) => ngoPost<{ ok: boolean; item?: NgoGrant; outcome?: string }>(`/api/v3/ngo/grants/${id}/spend`, b);
export const listMembers = () => ngoList<NgoMember>('/api/v3/ngo/members');
export const createMember = (b: { full_name: string; email?: string; tier?: string; annual_dues_cents?: number }) => ngoPost<{ ok: boolean; item: NgoMember }>('/api/v3/ngo/members', b);
export const listStipends = () => ngoList<NgoStipend>('/api/v3/ngo/stipends');
export const createStipend = (b: { volunteer_name: string; kind: StipendKind; tax_year: number; amount_cents: number; note?: string }) => ngoPost<{ ok: boolean; item: NgoStipend }>('/api/v3/ngo/stipends', b);
export const listCourses = () => ngoList<NgoCourse>('/api/v3/ngo/courses');
export const createCourse = (b: { title: string; track_level?: string; zpp_course_id?: string; zpp_certified: boolean; primary_teacher?: string; total_units: number; fee_cents: number }) => ngoPost<{ ok: boolean; item: NgoCourse }>('/api/v3/ngo/courses', b);
export const listZppPackets = () => ngoList<NgoZppPacket>('/api/v3/ngo/zpp-packets');
export const issueZppPacket = (b: { course_id: number; participant_name: string; participant_dob: string; participant_address: string; insurer_name: string; paid_fee_cents: number; paid_receipt_ref: string; attended_units: number; total_units: number }) => ngoPost<{ ok: boolean; item: NgoZppPacket }>('/api/v3/ngo/zpp-packets', b);
export const listPartnerCheckins = () => ngoList<NgoPartnerCheckin>('/api/v3/ngo/partner-checkins');
export const recordPartnerCheckin = (b: { course_id: number; partner_network: string; member_external_id: string; member_name: string; payout_cents?: number }) => ngoPost<{ ok: boolean; item: NgoPartnerCheckin }>('/api/v3/ngo/partner-checkins', b);
export const listChapters = () => ngoList<NgoChapter>('/api/v3/ngo/chapters');
export const createChapter = (b: { name: string; city: string; chapter_kind?: string; lead_name: string; active_volunteers?: number }) => ngoPost<{ ok: boolean; item: NgoChapter }>('/api/v3/ngo/chapters', b);
export const listOutreach = () => ngoList<NgoOutreachOrg>('/api/v3/ngo/outreach');
export const createOutreach = (b: { name: string; category: string; city?: string; contact_name?: string; contact_email?: string; dsgvo_opt_in: boolean; stage?: string }) => ngoPost<{ ok: boolean; item: NgoOutreachOrg }>('/api/v3/ngo/outreach', b);
export const checkContactDedupe = (name: string) => ngoGet<{ ok: boolean; result: DedupeCheckResult }>(`/api/v3/ngo/contacts/dedupe?name=${encodeURIComponent(name)}`).then((r) => r.result);
export const listSocialChannels = () => ngoList<NgoSocialChannel>('/api/v3/ngo/social/channels');
export const createSocialChannel = (b: { platform: string; handle: string; owner_name: string; owner_contact?: string; api_supported: boolean; auto_approved: boolean; require_bilingual_de_en: boolean }) => ngoPost<{ ok: boolean; item: NgoSocialChannel }>('/api/v3/ngo/social/channels', b);
export const listSocialDrops = () => ngoList<NgoPromoDrop>('/api/v3/ngo/social/drops');
export const createSocialDrop = (b: { event_title: string; event_date: string; visual_url: string; registration_url: string; copy_de: string; copy_en: string }) => ngoPost<{ ok: boolean; item: NgoPromoDrop }>('/api/v3/ngo/social/drops', b);
export const fanoutSocialDrop = (id: number) => ngoPost<{ ok: boolean; result: PromoFanoutResult; posted_externally?: boolean; external_bridge_required?: boolean; notice?: string }>(`/api/v3/ngo/social/drops/${id}/fanout`, {});
export const listSocialGroups = () => ngoList<NgoTargetGroup>('/api/v3/ngo/social/groups');
export const createSocialGroup = (b: { name: string; platform: string; city?: string; min_cooldown_days: number; posting_permitted: boolean; active: boolean }) => ngoPost<{ ok: boolean; item: NgoTargetGroup }>('/api/v3/ngo/social/groups', b);
export const shareSocialGroup = (b: { drop_id: number; group_id: number; days_since_last_share?: number }) => ngoPost<{ ok: boolean; item?: Record<string, unknown>; outcome?: string }>('/api/v3/ngo/social/groups/share', b);
export const auditSocialBanners = (currentDay = todayYmdInt()) => ngoList<BannerAuditRow>(`/api/v3/ngo/social/banners/audit?current_day=${currentDay}`);
export const listAdGrants = () => ngoList<NgoAdGrant>('/api/v3/ngo/ad-grants');
export const createAdGrant = (b: { name: string; tier: string; monthly_budget_cents: number; spent_cents: number; day_of_month?: number; days_in_month?: number; campaign_age_days: number; dsgvo_consent_ok?: boolean }) => ngoPost<{ ok: boolean; item: NgoAdGrant }>('/api/v3/ngo/ad-grants', b);
export const listMediaApprovals = () => ngoList<NgoMediaApproval>('/api/v3/ngo/media-approvals');
export const createMediaApproval = (b: { channel: string; title: string; payload_text: string; quoted_cost_cents: number; budget_cap_cents: number; language?: string }) => ngoPost<{ ok: boolean; item: NgoMediaApproval }>('/api/v3/ngo/media-approvals', b);
export const approveMedia = (id: number, expectedHash: string) => ngoPost<{ ok: boolean; item?: NgoMediaApproval }>(`/api/v3/ngo/media-approvals/${id}/approve`, { expected_hash: expectedHash });
export const publishMedia = (id: number, currentPayload: string) => ngoPost<{ ok: boolean; item?: NgoMediaApproval }>(`/api/v3/ngo/media-approvals/${id}/publish`, { current_payload: currentPayload });
export const listQuotes = () => ngoList<NgoVerifiedQuote>('/api/v3/ngo/quotes');
export const createQuote = (b: { author: string; source_title: string; source_ref?: string; quote_text: string; language?: string }) => ngoPost<{ ok: boolean; item: NgoVerifiedQuote }>('/api/v3/ngo/quotes', b);
export const verifyQuote = (candidate: string) => ngoPost<{ ok: boolean; result: VerifyQuoteResult }>('/api/v3/ngo/quotes/verify', { candidate }).then((r) => r.result);
export const listAeoArticles = () => ngoList<NgoAeoArticle>('/api/v3/ngo/aeo-articles');
export const createAeoArticle = (b: { slug: string; title: string; body_markdown: string; human_reviewed: boolean; has_helpline_box: boolean }) => ngoPost<{ ok: boolean; item: NgoAeoArticle }>('/api/v3/ngo/aeo-articles', b);
export const listWatchItems = () => ngoList<NgoWatchItem>('/api/v3/ngo/watch-items');
export const createWatchItem = (b: { source: string; title: string; sentiment_side: string; alert_kind: string }) => ngoPost<{ ok: boolean; item: NgoWatchItem }>('/api/v3/ngo/watch-items', b);
export const listLegalReviews = () => ngoList<NgoLegalReview>('/api/v3/ngo/legal-reviews');
export const createLegalReview = (b: { title: string; jurisdiction?: string; risk_findings?: string; compliance_status?: string }) => ngoPost<{ ok: boolean; item: NgoLegalReview }>('/api/v3/ngo/legal-reviews', b);
export const listFieldDevices = () => ngoList<NgoFieldDevice>('/api/v3/ngo/field-devices');
export const createFieldDevice = (b: { device_name: string; device_kind: string; location: string; last_heartbeat_epoch_secs: number; now_epoch_secs: number; stale_threshold_secs: number }) => ngoPost<{ ok: boolean; item: NgoFieldDevice }>('/api/v3/ngo/field-devices', b);
const defaultQuarterLabel = () => {
  const now = new Date();
  return `Q${Math.floor(now.getMonth() / 3) + 1} ${now.getFullYear()}`;
};
export const generateBoardReport = (periodLabel = defaultQuarterLabel()) => ngoPost<{ ok: boolean; report: NgoBoardReport }>('/api/v3/ngo/board-report', { period_label: periodLabel }).then((r) => r.report);
export const seedNgoDemo = () => ngoPost<{ ok: boolean; seeded: boolean }>('/api/v3/ngo/seed-demo', {});
