//! Pure Lean-4-mirrored Google Workspace hosted-domain SSO & Workspace Studio governance kernel.
//!
//! Mirrors `proof/GoogleWorkspaceSso.lean` 1-to-1. `#![forbid(unsafe_code)]`.

use serde::{Deserialize, Serialize};

use crate::banking::Role;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GoogleSsoDecision {
    AllowAdmin,
    AllowMember,
    DenyNotConfigured,
    DenyInvalidState,
    DenyEmailUnverified,
    DenyWrongDomain,
    DenyInvalidEmail,
}

impl GoogleSsoDecision {
    #[must_use]
    pub const fn is_allow(self) -> bool {
        matches!(self, Self::AllowAdmin | Self::AllowMember)
    }

    #[must_use]
    pub const fn assigned_role(self) -> Option<Role> {
        match self {
            Self::AllowAdmin => Some(Role::Owner),
            Self::AllowMember => Some(Role::Manager),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StudioAction {
    EnrollSteward,
    EndorseBaseline,
    ApproveSteward,
    AssignSteward,
    AgreeBaseline,
    RefineBaseline,
    ViewQuietHygiene,
}

/// Extract normalized lowercase domain after a single `@`, rejecting spoofed or malformed addresses.
#[must_use]
pub fn normalized_email_domain(email: &str) -> Option<String> {
    let clean = email.trim().to_ascii_lowercase();
    let (local, domain) = clean.split_once('@')?;
    if local.is_empty()
        || domain.is_empty()
        || domain.contains('@')
        || domain.contains(char::is_whitespace)
        || local.contains(char::is_whitespace)
        || !domain.contains('.')
    {
        return None;
    }
    Some(domain.to_owned())
}

/// Evaluate a Google Workspace `OAuth2` userinfo claim (mirrors `Statera.GoogleWorkspaceSso.evalGoogleSso`).
#[must_use]
pub fn evaluate_google_sso_claim(
    configured: bool,
    state_valid: bool,
    email: &str,
    email_verified: bool,
    hd_claim: Option<&str>,
    required_domain: &str,
    admin_emails: &[String],
) -> GoogleSsoDecision {
    if !configured {
        return GoogleSsoDecision::DenyNotConfigured;
    }
    if !state_valid {
        return GoogleSsoDecision::DenyInvalidState;
    }
    let Some(email_dom) = normalized_email_domain(email) else {
        return GoogleSsoDecision::DenyInvalidEmail;
    };
    if !email_verified {
        return GoogleSsoDecision::DenyEmailUnverified;
    }
    let req_dom = required_domain.trim().to_ascii_lowercase();
    if req_dom.is_empty() {
        return GoogleSsoDecision::DenyWrongDomain;
    }
    let hd_matches = hd_claim
        .map(|h| h.trim().to_ascii_lowercase())
        .is_some_and(|h| h == req_dom);
    let email_dom_matches = email_dom == req_dom;
    if !(hd_matches && email_dom_matches) {
        return GoogleSsoDecision::DenyWrongDomain;
    }
    let email_norm = email.trim().to_ascii_lowercase();
    let in_admin_list = admin_emails
        .iter()
        .any(|a| a.trim().eq_ignore_ascii_case(&email_norm));
    if in_admin_list {
        GoogleSsoDecision::AllowAdmin
    } else {
        GoogleSsoDecision::AllowMember
    }
}

/// Mirrors `Statera.GoogleWorkspaceSso.allowPasswordFallback`.
#[must_use]
pub const fn allow_password_fallback(
    google_sso_configured: bool,
    google_sso_only: bool,
    passkey_only: bool,
) -> bool {
    !(passkey_only || (google_sso_configured && google_sso_only))
}

/// Mirrors `Statera.GoogleWorkspaceSso.allowStudioAction`.
#[must_use]
pub const fn allow_studio_action(role: Role, action: StudioAction) -> bool {
    let is_admin = matches!(role, Role::Owner);
    let is_org_member = matches!(role, Role::Owner | Role::Manager);
    if !is_org_member {
        return false;
    }
    match action {
        StudioAction::EnrollSteward | StudioAction::EndorseBaseline => true,
        StudioAction::ApproveSteward
        | StudioAction::AssignSteward
        | StudioAction::AgreeBaseline
        | StudioAction::RefineBaseline
        | StudioAction::ViewQuietHygiene => is_admin,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommunityRoute {
    Overview,
    Prompts,
    Upgrades,
    Apps,
    Workspace,
    Projects,
    Decisions,
    Meetings,
    AdminFinance,
    AdminSystem,
}

/// Mirrors `Statera.GoogleWorkspaceSso.allowCommunityRoute` 1-to-1.
#[must_use]
pub const fn allow_community_route(role: Role, is_community_profile: bool, route: CommunityRoute) -> bool {
    if matches!(role, Role::Owner) || !is_community_profile {
        return true;
    }
    matches!(
        route,
        CommunityRoute::Overview
            | CommunityRoute::Prompts
            | CommunityRoute::Upgrades
            | CommunityRoute::Apps
            | CommunityRoute::Workspace
            | CommunityRoute::Projects
            | CommunityRoute::Decisions
            | CommunityRoute::Meetings
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_hosted_domain_verified_and_non_escalation() {
        let admins = vec!["admin@example.org".to_owned()];
        assert_eq!(
            evaluate_google_sso_claim(
                false,
                true,
                "admin@example.org",
                true,
                Some("example.org"),
                "example.org",
                &admins
            ),
            GoogleSsoDecision::DenyNotConfigured
        );
        assert_eq!(
            evaluate_google_sso_claim(
                true,
                false,
                "admin@example.org",
                true,
                Some("example.org"),
                "example.org",
                &admins
            ),
            GoogleSsoDecision::DenyInvalidState
        );
        assert_eq!(
            evaluate_google_sso_claim(
                true,
                true,
                "admin@example.org",
                false,
                Some("example.org"),
                "example.org",
                &admins
            ),
            GoogleSsoDecision::DenyEmailUnverified
        );
        // Adversarial suffix spoof MUST be rejected
        assert_eq!(
            evaluate_google_sso_claim(
                true,
                true,
                "attacker@example.org.evil.com",
                true,
                Some("example.org"),
                "example.org",
                &admins
            ),
            GoogleSsoDecision::DenyWrongDomain
        );
        // Missing hd claim MUST be rejected
        assert_eq!(
            evaluate_google_sso_claim(
                true,
                true,
                "member@example.org",
                true,
                None,
                "example.org",
                &admins
            ),
            GoogleSsoDecision::DenyWrongDomain
        );
        // Verified member never elevates to Admin
        assert_eq!(
            evaluate_google_sso_claim(
                true,
                true,
                "member@example.org",
                true,
                Some("example.org"),
                "example.org",
                &admins
            ),
            GoogleSsoDecision::AllowMember
        );
        // Recognized Workspace Admin gets Owner
        assert_eq!(
            evaluate_google_sso_claim(
                true,
                true,
                "Admin@Example.org",
                true,
                Some("example.org"),
                "example.org",
                &admins
            ),
            GoogleSsoDecision::AllowAdmin
        );
        assert!(!allow_password_fallback(true, true, false));
        assert!(!allow_studio_action(Role::Manager, StudioAction::ApproveSteward));
        assert!(allow_studio_action(Role::Manager, StudioAction::EnrollSteward));
        assert!(allow_studio_action(Role::Owner, StudioAction::ApproveSteward));
        assert!(!allow_studio_action(Role::TaxAdvisor, StudioAction::EnrollSteward));
        assert!(!allow_community_route(Role::Manager, true, CommunityRoute::AdminFinance));
        assert!(!allow_community_route(Role::Manager, true, CommunityRoute::AdminSystem));
        assert!(allow_community_route(Role::Manager, true, CommunityRoute::Workspace));
        assert!(allow_community_route(Role::Owner, true, CommunityRoute::AdminFinance));
    }
}
