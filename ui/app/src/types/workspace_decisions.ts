export interface WsActorStamp {
  email: string;
  at: string;
}

export interface WsPillar {
  id: string;
  order: number;
  title: string;
  tagline: string;
  agreed_practice: string;
  catalog_practice: string;
  custom_practice: string;
  why_people_love_it: string;
  tools: string[];
  status: string;
  agreed_by: WsActorStamp[];
  endorsed_by: WsActorStamp[];
  notes: unknown[];
}

export interface WsSteward {
  name: string;
  email: string;
  role_title: string;
  approved_by: string;
  approved_at: string;
}

export interface WsPendingSteward {
  name: string;
  email: string;
  role_title: string;
  note: string;
  requested_at: string;
}

export interface WsTool {
  id: string;
  name: string;
  category: string;
  pricing_tier: string;
  cost: string;
  status: string;
  multi_head_capable: boolean;
  provider: string;
  offer: string;
  signal_match: string;
  apply_path: string;
  steward_scope_hint: string;
  stewards: WsSteward[];
  pending: WsPendingSteward[];
  using_catalog_steward_hint?: boolean;
}

export interface WsTeam {
  name: string;
  kind: string;
  member_count: number;
  members: string[];
  signals: string[];
  suggestion: string;
}

export interface WsQuietItem {
  account: string;
  flag: string;
  detail: string;
  suggested_step: string;
}

export interface WsSnapshot {
  org_name?: string;
  domain?: string;
  active_users?: number;
  storage_used_tb?: number;
  storage_quota_tb?: number;
  teams?: WsTeam[];
  quiet_hygiene?: WsQuietItem[];
}

export interface WorkspaceOverviewPayload {
  ok: boolean;
  pillars: WsPillar[];
  tools: WsTool[];
  snapshot: WsSnapshot | null;
  snapshot_synced_at: string | null;
  snapshot_synced_by?: string | null;
  pending_steward_count: number;
  is_admin: boolean;
}

export interface DriveGuidePayload {
  ok: boolean;
  markdown: string;
  privacy: boolean;
}

export type DecisionPack = 'community' | 'hospitality' | 'lab' | 'personal';

export type DecisionVerdict =
  | 'approve'
  | 'approve_edit'
  | 'defer'
  | 'reject'
  | 'delegate'
  | 'learn_similar';

export interface DecisionCardItem {
  id: string | number;
  source_kind: string;
  dedupe_key: string;
  floor: string;
  undo_class: string;
  draft_verb: string;
  lane: string;
  score: number;
  urgency_bp: number;
  impact_bp: number;
  confidence_bp: number;
  requester_key: string;
  topic_key: string;
  payload_hash: string | number;
  has_inverse: boolean;
  t1_marked: boolean;
  art9_marked: boolean;
  delegable: boolean;
  title: string;
  why: string;
  consequence: string;
  draft_json: string | Record<string, unknown> | unknown[] | null;
  rollback_text: string;
  pack: DecisionPack | string;
  status: string;
  due_at: string | number | null;
  deferred_until: string | number | null;
  quiet_reason: string;
  created_at: string | number;
}

export interface TasteRuleItem {
  id: string | number;
  source_kind: string;
  draft_verb: string;
  requester_key: string;
  topic_key: string;
  floor_at_learn: string;
  band: string;
  action: string;
  rule_sentence: string;
  support: number;
  contradict: number;
  applies: number;
  max_applies: number;
  quarantined: boolean;
  quarantine_reason: string;
  expires_at: string | number;
}

export interface DecisionInboxCounts {
  now: number;
  glance: number;
  quiet: number;
  resolved: number;
  rules: number;
}

export interface DecisionInboxPayload {
  ok: boolean;
  pack: DecisionPack;
  autos_armed: boolean;
  surprise_bp: number;
  external_send_until: number;
  lean_theorems: number;
  counts: DecisionInboxCounts;
  now: DecisionCardItem[];
  glance: DecisionCardItem[];
  quiet: DecisionCardItem[];
  resolved: DecisionCardItem[];
  taste_rules: TasteRuleItem[];
}

export type PromptSensitivity = 'public_community' | 'internal_team' | 'personal_pii' | 'art9_health_belief' | 'tier1_strict';

export interface PromptDonorConfig {
  user_id: number;
  email: string;
  opted_in: boolean;
  auto_distribute: boolean;
  reset_at_sec: number;
  window_sec: number;
  used_in_cycle: number;
  max_per_cycle: number;
  allow_internal: boolean;
  tools_csv: string;
  notes: string;
  in_reset_window: boolean;
  seconds_until_reset: number;
  updated_at: string;
}

export interface PromptTaskItem {
  id: number;
  company_id: number;
  requester_id: number;
  requester_email: string;
  title: string;
  prompt_body: string;
  expected_output: string;
  sensitivity: PromptSensitivity;
  is_heavy: boolean;
  preferred_tools: string;
  tags: string;
  status: 'open' | 'assigned' | 'completed';
  assigned_donor_id: number;
  assigned_donor_email: string;
  lease_expires_sec: number;
  result_md: string;
  completed_by_email: string;
  created_at: string;
  updated_at: string;
  completed_at: string;
}

export interface PromptCommonsOverview {
  ok: boolean;
  lean_theorems: number;
  now_sec: number;
  my_user_id: number;
  my_email: string;
  my_donor: PromptDonorConfig;
  active_donors_count: number;
  donors_in_window_count: number;
  counts: { open: number; assigned: number; completed: number; mine_requested: number; mine_assigned: number };
  tasks: PromptTaskItem[];
}

export type UpgradeStage = 'proposal' | 'rc' | 'stable' | 'retired';
export type RepoVisibility = 'public' | 'private_collaborator' | 'private_deploy_key' | 'forgejo_internal';

export interface UpgradeOrgPolicy {
  reviewer_github_handle: string;
  forgejo_base_url: string;
  deploy_pubkey_hint: string;
  updated_at: string;
}

export interface UpgradeGithubLink {
  user_id: number;
  user_email: string;
  github_handle: string;
  default_repo_url: string;
  default_visibility: RepoVisibility;
  agent_lane: string;
  updated_at: string;
}

export interface UpgradeGates {
  ci_passed: boolean;
  lean_passed: boolean;
  visual_passed: boolean;
  rc_soak_passed: boolean;
  pq_signature_valid: boolean;
  migration_idempotent: boolean;
  rollback_snapshot_ready: boolean;
}

export interface UpgradeProposalItem {
  id: number;
  company_id: number;
  author_id: number;
  author_email: string;
  author_github: string;
  title: string;
  summary: string;
  upgrade_kind: string;
  repo_url: string;
  branch_or_pr: string;
  commit_sha: string;
  visibility: RepoVisibility;
  private_share_ready: boolean;
  reviewer_handle: string;
  artifact_url: string;
  migration_ts: number;
  project_task_id: number;
  share_scope: 'merge_request' | 'share_with_volunteers';
  share_approval_status: 'pending_admin' | 'approved_for_sharing' | 'approved_for_merge' | 'rejected';
  changelog_md: string;
  stage: UpgradeStage;
  gates: UpgradeGates;
  share_grant_cmd: string;
  share_revoke_cmd: string;
  review_note: string;
  promoted_by_email: string;
  created_at: string;
  updated_at: string;
}

export interface AppliedMigrationItem {
  migration_ts: number;
  proposal_id: number;
  title: string;
  applied_by_email: string;
  snapshot_ref: string;
  applied_at: string;
}

export interface FeaturePollOption {
  index: number;
  label: string;
  votes: number;
}

export interface FeaturePollItem {
  id: number;
  title: string;
  description: string;
  status: 'open' | 'closed';
  created_by_email: string;
  created_at: string;
  closed_at: string;
  total_votes: number;
  my_vote: number | null;
  options: FeaturePollOption[];
}

export interface UpgradesOverviewPayload {
  ok: boolean;
  lean_theorems: number;
  is_admin: boolean;
  my_user_id: number;
  my_email: string;
  my_link: UpgradeGithubLink;
  org_policy: UpgradeOrgPolicy;
  last_migration_ts: number;
  counts: { proposal: number; rc: number; stable: number; retired: number; migrations_applied: number; open_polls: number };
  proposals: UpgradeProposalItem[];
  applied_migrations: AppliedMigrationItem[];
  polls: FeaturePollItem[];
}
