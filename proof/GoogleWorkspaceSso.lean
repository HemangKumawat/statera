/-
  Statera.GoogleWorkspaceSso — Kernel-Checked Google Workspace Hosted-Domain SSO
  and Workspace Studio Steward Governance Invariants (0 sorryAx).

  Mirrored 1-to-1 by `crates/statera-core/src/google_sso.rs`.
  Covers:
  1. Fail-closed Google Workspace OAuth2 hosted-domain (`hd`) and `email_verified` gating.
  2. Strict CSRF `state` validation and SSO-only password lockdown.
  3. Non-escalation: verified non-admin org members NEVER receive Owner/Admin privilege.
  4. Workspace Studio steward governance: any verified org member may enroll/endorse,
     while only Workspace Admins (`isAdmin = true`) may approve/assign stewards or lock Baseline.
  5. Privacy-mode Master Volunteer Drive Guide email scrubbing invariant.
-/

namespace Statera.GoogleWorkspaceSso

inductive SsoDecision where
  | allowAdmin
  | allowMember
  | denyNotConfigured
  | denyInvalidState
  | denyEmailUnverified
  | denyWrongDomain
  | denyInvalidEmail
  deriving DecidableEq, Repr

/-- Pure hosted-domain Google OAuth2 claim evaluator (mirrors Rust `evaluate_google_sso_claim`). -/
def evalGoogleSso
    (configured stateValid emailWellFormed emailVerified hdMatches emailDomainMatches inAdminList : Bool) :
    SsoDecision :=
  if !configured then .denyNotConfigured
  else if !stateValid then .denyInvalidState
  else if !emailWellFormed then .denyInvalidEmail
  else if !emailVerified then .denyEmailUnverified
  else if !(hdMatches && emailDomainMatches) then .denyWrongDomain
  else if inAdminList then .allowAdmin
  else .allowMember

def isAllow (d : SsoDecision) : Bool :=
  match d with
  | .allowAdmin | .allowMember => true
  | _ => false

/-- When `googleSsoOnly` is enabled alongside a configured Google SSO client, password login is refused. -/
def allowPasswordFallback (googleSsoConfigured googleSsoOnly passkeyOnly : Bool) : Bool :=
  if passkeyOnly then false
  else if googleSsoConfigured && googleSsoOnly then false
  else true

inductive StudioAction where
  | enrollSteward
  | endorseBaseline
  | approveSteward
  | assignSteward
  | agreeBaseline
  | refineBaseline
  | viewQuietHygiene
  deriving DecidableEq, Repr

/-- Pure Workspace Studio role-governance evaluator (Owner/Admin vs org Volunteer). -/
def allowStudioAction (isAdmin isOrgMember : Bool) (act : StudioAction) : Bool :=
  if !isOrgMember then false
  else
    match act with
    | .enrollSteward | .endorseBaseline => true
    | .approveSteward | .assignSteward | .agreeBaseline | .refineBaseline | .viewQuietHygiene =>
        isAdmin

/-- Master Volunteer Drive Guide email exposure check under privacy / screen-share mode. -/
def guideExposesStewardEmail (privacyMode hasStewardEmail : Bool) : Bool :=
  if privacyMode then false else hasStewardEmail

/-! ### Kernel-Checked Theorems -/

theorem sso_unconfigured_always_denies
    (st ew ev hd dm adm : Bool) :
    evalGoogleSso false st ew ev hd dm adm = .denyNotConfigured := by
  rfl

theorem sso_invalid_state_always_denies
    (ew ev hd dm adm : Bool) :
    evalGoogleSso true false ew ev hd dm adm = .denyInvalidState := by
  rfl

theorem sso_unverified_email_always_denies
    (hd dm adm : Bool) :
    evalGoogleSso true true true false hd dm adm = .denyEmailUnverified := by
  rfl

theorem sso_wrong_hd_always_denies
    (dm adm : Bool) :
    evalGoogleSso true true true true false dm adm = .denyWrongDomain := by
  rfl

theorem sso_wrong_email_domain_always_denies
    (hd adm : Bool) :
    evalGoogleSso true true true true hd false adm = .denyWrongDomain := by
  cases hd <;> rfl

theorem sso_non_admin_never_elevates
    (cfg st ew ev hd dm : Bool) :
    evalGoogleSso cfg st ew ev hd dm false ≠ .allowAdmin := by
  cases cfg <;> cases st <;> cases ew <;> cases ev <;> cases hd <;> cases dm <;> decide

theorem sso_allow_requires_verified_domain
    (cfg st ew ev hd dm adm : Bool)
    (h : isAllow (evalGoogleSso cfg st ew ev hd dm adm) = true) :
    cfg = true ∧ st = true ∧ ew = true ∧ ev = true ∧ hd = true ∧ dm = true := by
  cases cfg <;> cases st <;> cases ew <;> cases ev <;> cases hd <;> cases dm <;> cases adm <;> simp_all [evalGoogleSso, isAllow]

theorem sso_only_blocks_password_fallback
    (passkeyOnly : Bool) :
    allowPasswordFallback true true passkeyOnly = false := by
  cases passkeyOnly <;> rfl

theorem studio_non_admin_cannot_approve_or_view_hygiene
    (isMember : Bool) :
    allowStudioAction false isMember .approveSteward = false ∧
    allowStudioAction false isMember .assignSteward = false ∧
    allowStudioAction false isMember .agreeBaseline = false ∧
    allowStudioAction false isMember .viewQuietHygiene = false := by
  cases isMember <;> decide

theorem studio_member_can_enroll_and_endorse :
    allowStudioAction false true .enrollSteward = true ∧
    allowStudioAction false true .endorseBaseline = true := by
  decide

theorem studio_outsider_always_denied (isAdmin : Bool) (act : StudioAction) :
    allowStudioAction isAdmin false act = false := by
  cases isAdmin <;> cases act <;> rfl

theorem drive_guide_privacy_always_scrubs_emails (hasEmail : Bool) :
    guideExposesStewardEmail true hasEmail = false := by
  cases hasEmail <;> rfl

inductive CommunityRoute where
  | overview | prompts | upgrades | apps | workspace | projects | decisions | meetings
  | adminFinance | adminSystem
  deriving DecidableEq, Repr

/-- Pure volunteer-UI surface filter for community chapter profiles: non-admins get the 8 populated
    volunteer routes (incl. read/browse Plugin Store) and never land on blank ERP finance or admin-only system screens. -/
def allowCommunityRoute (isAdmin isCommunityProfile : Bool) (r : CommunityRoute) : Bool :=
  if isAdmin then true
  else if !isCommunityProfile then true
  else
    match r with
    | .overview | .prompts | .upgrades | .apps | .workspace | .projects | .decisions | .meetings => true
    | .adminFinance | .adminSystem => false

theorem volunteer_never_sees_blank_admin_finance :
    allowCommunityRoute false true .adminFinance = false := rfl

theorem volunteer_never_sees_admin_system :
    allowCommunityRoute false true .adminSystem = false := rfl

theorem volunteer_always_has_core_community_routes :
    allowCommunityRoute false true .overview = true ∧
    allowCommunityRoute false true .prompts = true ∧
    allowCommunityRoute false true .upgrades = true ∧
    allowCommunityRoute false true .apps = true ∧
    allowCommunityRoute false true .workspace = true ∧
    allowCommunityRoute false true .projects = true ∧
    allowCommunityRoute false true .decisions = true ∧
    allowCommunityRoute false true .meetings = true := by
  decide

theorem admin_sees_all_community_routes (isCommunity : Bool) (r : CommunityRoute) :
    allowCommunityRoute true isCommunity r = true := by
  rfl

#print axioms sso_unconfigured_always_denies
#print axioms sso_invalid_state_always_denies
#print axioms sso_unverified_email_always_denies
#print axioms sso_wrong_hd_always_denies
#print axioms sso_wrong_email_domain_always_denies
#print axioms sso_non_admin_never_elevates
#print axioms sso_allow_requires_verified_domain
#print axioms sso_only_blocks_password_fallback
#print axioms studio_non_admin_cannot_approve_or_view_hygiene
#print axioms studio_member_can_enroll_and_endorse
#print axioms studio_outsider_always_denied
#print axioms drive_guide_privacy_always_scrubs_emails
#print axioms volunteer_never_sees_blank_admin_finance
#print axioms volunteer_never_sees_admin_system
#print axioms volunteer_always_has_core_community_routes
#print axioms admin_sees_all_community_routes

end Statera.GoogleWorkspaceSso
