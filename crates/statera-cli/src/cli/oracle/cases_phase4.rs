//! Phase 4 differential test vectors: Google Workspace SSO, Workspace Studio governance,
//! Decision Inbox Safety (44 Lean theorems), and Omarchy Release Consolidation (24 theorems).

use statera_core::banking::Role;
use statera_core::consolidation_release::{
    ConsolidationRole, GateEvidence, MigrationStep, ProposalCheck, ReleaseStage, RepoVisibility,
    can_apply_migration, can_approve_private_share, can_submit_proposal, promote_release,
};
use statera_core::decision_inbox::{
    DecisionItem, DecisionSource, DecisionVerdict, DraftVerb, InboxPack, SafetyFloor, SafetyMarks,
    UndoClass, admit_floor, mint_auto, score,
};
use statera_core::google_sso::{
    GoogleSsoDecision, CommunityRoute, StudioAction, allow_community_route, allow_studio_action,
    evaluate_google_sso_claim,
};
use statera_core::prompt_commons::{
    DEFAULT_WINDOW_SEC, DonorPolicy, PromptSensitivity, PromptTaskState, can_auto_assign,
};

fn sso_str(d: GoogleSsoDecision) -> String {
    match d {
        GoogleSsoDecision::AllowAdmin => "allow_admin",
        GoogleSsoDecision::AllowMember => "allow_member",
        GoogleSsoDecision::DenyNotConfigured => "deny_not_configured",
        GoogleSsoDecision::DenyInvalidState => "deny_invalid_state",
        GoogleSsoDecision::DenyEmailUnverified => "deny_email_unverified",
        GoogleSsoDecision::DenyWrongDomain => "deny_wrong_domain",
        GoogleSsoDecision::DenyInvalidEmail => "deny_invalid_email",
    }
    .to_owned()
}

pub(super) fn phase4_differential_cases() -> Vec<(String, String)> {
    let admins = vec!["admin@example.org".to_owned()];
    let open_item = DecisionItem {
        company_id: 1,
        actor_id: 1,
        floor: SafetyFloor::Open,
        undo: UndoClass::Local,
        confidence_bp: 8_500,
        urgency_bp: 5_000,
        payload_hash: 1,
        key_hash: 9,
        t1_marked: false,
        art9_marked: false,
        has_inverse: true,
        draft: DraftVerb::ApplyLocal,
    };
    let full_ev = GateEvidence {
        ci_passed: true,
        lean_passed: true,
        visual_passed: true,
        rc_soak_passed: true,
        pq_signature_valid: true,
        migration_idempotent: true,
        rollback_snapshot_ready: true,
    };
    let mut bad_lean = full_ev;
    bad_lean.lean_passed = false;

    vec![
        (
            "google_sso|1|1|1|1|1|1|1".to_owned(),
            sso_str(evaluate_google_sso_claim(
                true, true, "admin@example.org", true, Some("example.org"), "example.org", &admins,
            )),
        ),
        (
            "google_sso|1|1|1|1|1|1|0".to_owned(),
            sso_str(evaluate_google_sso_claim(
                true, true, "member@example.org", true, Some("example.org"), "example.org", &admins,
            )),
        ),
        (
            "google_sso|1|1|1|1|0|0|0".to_owned(),
            sso_str(evaluate_google_sso_claim(
                true, true, "evil@example.org.evil.com", true, Some("evil.com"), "example.org", &admins,
            )),
        ),
        (
            "studio_action|0|1|enroll".to_owned(),
            if allow_studio_action(Role::Manager, StudioAction::EnrollSteward) { "allow" } else { "deny" }.to_owned(),
        ),
        (
            "studio_action|0|1|approve".to_owned(),
            if allow_studio_action(Role::Manager, StudioAction::ApproveSteward) { "allow" } else { "deny" }.to_owned(),
        ),
        (
            "studio_action|1|1|hygiene".to_owned(),
            if allow_studio_action(Role::Owner, StudioAction::ViewQuietHygiene) { "allow" } else { "deny" }.to_owned(),
        ),
        (
            "decision_admit|community|sepa|0|0|0|0".to_owned(),
            admit_floor(InboxPack::Community, DecisionSource::Sepa, SafetyMarks::default()).as_str().to_owned(),
        ),
        (
            "decision_admit|community|sepa|1|0|0|0".to_owned(),
            admit_floor(InboxPack::Community, DecisionSource::Sepa, SafetyMarks { t1: true, ..Default::default() })
                .as_str()
                .to_owned(),
        ),
        (
            "decision_mint|open|local|8500|1499|2|1|1|1".to_owned(),
            if mint_auto(&open_item, DecisionVerdict::LearnSimilar, true, 1_499, 2) { "allow" } else { "deny" }.to_owned(),
        ),
        (
            "decision_mint|open|local|8500|1500|2|1|1|1".to_owned(),
            if mint_auto(&open_item, DecisionVerdict::LearnSimilar, true, 1_500, 2) { "allow" } else { "deny" }.to_owned(),
        ),
        (
            "decision_score|10000|9999|0|0".to_owned(),
            score(10_000, 9_999, 0, false).to_string(),
        ),
        (
            "decision_score|10000|9999|0|1".to_owned(),
            score(10_000, 9_999, 0, true).to_string(),
        ),
        (
            "consol_promote|proposal|rc|maintainer|1|0|1|1|1|1|1".to_owned(),
            promote_release(ReleaseStage::Proposal, ReleaseStage::Rc, ConsolidationRole::Maintainer, bad_lean)
                .as_str()
                .to_owned(),
        ),
        (
            "consol_migrate|200|100|1|1".to_owned(),
            if can_apply_migration(MigrationStep { timestamp: 200, last_applied: 100, snapshot_ready: true, idempotent: true }) {
                "allow"
            } else {
                "deny"
            }
            .to_owned(),
        ),
        (
            "community_route|0|1|admin_finance".to_owned(),
            if allow_community_route(Role::Manager, true, CommunityRoute::AdminFinance) { "allow" } else { "deny" }.to_owned(),
        ),
        (
            "community_route|0|1|workspace".to_owned(),
            if allow_community_route(Role::Manager, true, CommunityRoute::Workspace) { "allow" } else { "deny" }.to_owned(),
        ),
        (
            "community_route|1|1|admin_finance".to_owned(),
            if allow_community_route(Role::Owner, true, CommunityRoute::AdminFinance) { "allow" } else { "deny" }.to_owned(),
        ),
        (
            "community_route|0|1|upgrades".to_owned(),
            if allow_community_route(Role::Manager, true, CommunityRoute::Upgrades) { "allow" } else { "deny" }.to_owned(),
        ),
        (
            "community_route|0|1|apps".to_owned(),
            if allow_community_route(Role::Manager, true, CommunityRoute::Apps) { "allow" } else { "deny" }.to_owned(),
        ),
        (
            "consol_submit|1|1|1|1|0|private_collaborator".to_owned(),
            if can_submit_proposal(ProposalCheck {
                is_org_member: true, has_github_link: true, repo_url_valid: true,
                visibility: RepoVisibility::PrivateCollaborator,
                private_share_ready: true, stores_master_token: false,
            }) { "allow" } else { "deny" }.to_owned(),
        ),
        (
            "consol_submit|1|1|1|1|1|private_collaborator".to_owned(),
            if can_submit_proposal(ProposalCheck {
                is_org_member: true, has_github_link: true, repo_url_valid: true,
                visibility: RepoVisibility::PrivateCollaborator,
                private_share_ready: true, stores_master_token: true,
            }) { "allow" } else { "deny" }.to_owned(),
        ),
        (
            "consol_share_approve|volunteer".to_owned(),
            if can_approve_private_share(ConsolidationRole::Volunteer) { "allow" } else { "deny" }.to_owned(),
        ),
        (
            "consol_share_approve|maintainer".to_owned(),
            if can_approve_private_share(ConsolidationRole::Maintainer) { "allow" } else { "deny" }.to_owned(),
        ),
        (
            "prompt_assign|42|7|100000|86400|0|3|20000|1|1|0|0|0|0|public_community".to_owned(),
            if can_auto_assign(
                &DonorPolicy {
                    donor_id: 42, opted_in: true, auto_distribute: true, reset_at_sec: 100_000,
                    window_sec: DEFAULT_WINDOW_SEC, used_in_cycle: 0, max_per_cycle: 3,
                    allow_internal: false, credentials_stored: false,
                },
                &PromptTaskState {
                    requester_id: 7, sensitivity: PromptSensitivity::PublicCommunity, is_heavy: true,
                    lease_active: false, lease_expires_sec: 23_600, completed: false,
                },
                20_000,
            ) { "allow" } else { "deny" }.to_owned(),
        ),
        (
            "prompt_assign|42|7|100000|86400|0|3|10000|1|1|0|0|0|0|public_community".to_owned(),
            if can_auto_assign(
                &DonorPolicy {
                    donor_id: 42, opted_in: true, auto_distribute: true, reset_at_sec: 100_000,
                    window_sec: DEFAULT_WINDOW_SEC, used_in_cycle: 0, max_per_cycle: 3,
                    allow_internal: false, credentials_stored: false,
                },
                &PromptTaskState {
                    requester_id: 7, sensitivity: PromptSensitivity::PublicCommunity, is_heavy: true,
                    lease_active: false, lease_expires_sec: 13_600, completed: false,
                },
                10_000,
            ) { "allow" } else { "deny" }.to_owned(),
        ),
        (
            "prompt_assign|42|7|100000|86400|0|3|20000|1|1|0|0|0|0|tier1_strict".to_owned(),
            if can_auto_assign(
                &DonorPolicy {
                    donor_id: 42, opted_in: true, auto_distribute: true, reset_at_sec: 100_000,
                    window_sec: DEFAULT_WINDOW_SEC, used_in_cycle: 0, max_per_cycle: 3,
                    allow_internal: false, credentials_stored: false,
                },
                &PromptTaskState {
                    requester_id: 7, sensitivity: PromptSensitivity::Tier1Strict, is_heavy: true,
                    lease_active: false, lease_expires_sec: 23_600, completed: false,
                },
                20_000,
            ) { "allow" } else { "deny" }.to_owned(),
        ),
        (
            "prompt_assign|42|7|100000|86400|0|3|20000|1|1|0|1|0|0|public_community".to_owned(),
            if can_auto_assign(
                &DonorPolicy {
                    donor_id: 42, opted_in: true, auto_distribute: true, reset_at_sec: 100_000,
                    window_sec: DEFAULT_WINDOW_SEC, used_in_cycle: 0, max_per_cycle: 3,
                    allow_internal: false, credentials_stored: true,
                },
                &PromptTaskState {
                    requester_id: 7, sensitivity: PromptSensitivity::PublicCommunity, is_heavy: true,
                    lease_active: false, lease_expires_sec: 23_600, completed: false,
                },
                20_000,
            ) { "allow" } else { "deny" }.to_owned(),
        ),
        (
            "prompt_assign|7|7|100000|86400|0|3|20000|1|1|0|0|0|0|public_community".to_owned(),
            if can_auto_assign(
                &DonorPolicy {
                    donor_id: 7, opted_in: true, auto_distribute: true, reset_at_sec: 100_000,
                    window_sec: DEFAULT_WINDOW_SEC, used_in_cycle: 0, max_per_cycle: 3,
                    allow_internal: false, credentials_stored: false,
                },
                &PromptTaskState {
                    requester_id: 7, sensitivity: PromptSensitivity::PublicCommunity, is_heavy: true,
                    lease_active: false, lease_expires_sec: 23_600, completed: false,
                },
                20_000,
            ) { "allow" } else { "deny" }.to_owned(),
        ),
    ]
}
