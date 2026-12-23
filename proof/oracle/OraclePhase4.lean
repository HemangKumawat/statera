import GoogleWorkspaceSso
import DecisionInboxSafety
import ConsolidationReleaseSafety
import PromptCommonsSafety

/-!
# Statera.OraclePhase4 — Direct-Import Oracles for Google Workspace SSO,
Workspace Studio Governance, Decision Inbox Safety & Omarchy Release Consolidation.
-/

namespace Statera.Oracle

def checkGoogleSso (cfg st ew ev hd dm adm : Bool) : String :=
  match Statera.GoogleWorkspaceSso.evalGoogleSso cfg st ew ev hd dm adm with
  | .allowAdmin => "allow_admin"
  | .allowMember => "allow_member"
  | .denyNotConfigured => "deny_not_configured"
  | .denyInvalidState => "deny_invalid_state"
  | .denyEmailUnverified => "deny_email_unverified"
  | .denyWrongDomain => "deny_wrong_domain"
  | .denyInvalidEmail => "deny_invalid_email"

def checkStudioAction (isAdmin isOrg : Bool) (act : String) : String :=
  let a : Option Statera.GoogleWorkspaceSso.StudioAction := match act with
    | "enroll" => some .enrollSteward
    | "endorse" => some .endorseBaseline
    | "approve" => some .approveSteward
    | "assign" => some .assignSteward
    | "agree" => some .agreeBaseline
    | "refine" => some .refineBaseline
    | "hygiene" => some .viewQuietHygiene
    | _ => none
  match a with
  | some actVal => if Statera.GoogleWorkspaceSso.allowStudioAction isAdmin isOrg actVal then "allow" else "deny"
  | none => "deny"

private def floorStr : DecisionInboxSafety.Floor → String
  | .open => "open"
  | .externalSend => "external_send"
  | .financial => "financial"
  | .destructive => "destructive"
  | .privilege => "privilege"
  | .tier1Strict => "tier1_strict"
  | .art9 => "art9"
  | .unknown => "unknown"

def checkDecisionAdmit (pack src : String) (t1 a9 dst prv : Bool) : String :=
  let p : DecisionInboxSafety.Pack := match pack with
    | "community" => .community | "hospitality" => .hospitality | "lab" => .lab | _ => .personal
  let s : DecisionInboxSafety.Source := match src with
    | "sepa" => .sepa | "steward" => .stewardEnroll | "draft" => .messageDraft
    | "calendar" => .calendarConflict | "agent" => .agentTool | _ => .unknownSource
  floorStr (DecisionInboxSafety.admitFloor p s ⟨t1, a9, dst, prv⟩)

def checkDecisionMint (flStr undoStr : String) (conf dwell spec : Nat) (hasInv human isLearn : Bool) : String :=
  let fl : DecisionInboxSafety.Floor := match flStr with
    | "open" => .open | "financial" => .financial | "privilege" => .privilege | _ => .unknown
  let un : DecisionInboxSafety.Undo := match undoStr with
    | "local" => .local | "compensate" => .compensate | _ => .irreversible
  let item : DecisionInboxSafety.Item :=
    ⟨1, 1, fl, un, conf, 5000, 1, 9, false, false, hasInv, .applyLocal⟩
  let v : DecisionInboxSafety.Verdict := if isLearn then .learnSimilar else .approve
  if DecisionInboxSafety.mintAuto item v human dwell spec then "allow" else "deny"

def checkDecisionScore (base up down : Nat) (openFl : Bool) : String :=
  toString (DecisionInboxSafety.score base up down openFl)

def checkConsolidationPromote (curStr tgtStr actorStr : String) (ci lean vis soak pq idem snap : Bool) : String :=
  let parseStage : String → Statera.ConsolidationReleaseSafety.Stage
    | "rc" => .rc | "stable" => .stable | "retired" => .retired | _ => .proposal
  let actor : Statera.ConsolidationReleaseSafety.ActorRole := match actorStr with
    | "maintainer" => .maintainer | "reviewer" => .reviewer | _ => .volunteer
  let ev : Statera.ConsolidationReleaseSafety.GateEvidence := ⟨ci, lean, vis, soak, pq, idem, snap⟩
  match Statera.ConsolidationReleaseSafety.promote (parseStage curStr) (parseStage tgtStr) actor ev with
  | .proposal => "proposal"
  | .rc => "rc"
  | .stable => "stable"
  | .retired => "retired"

def checkConsolidationMigrate (ts last : Nat) (snap idem : Bool) : String :=
  if Statera.ConsolidationReleaseSafety.canApplyMigration ⟨ts, last, snap, idem⟩ then "allow" else "deny"

def checkCommunityRoute (isAdmin isCommunity : Bool) (r : String) : String :=
  let sr : Statera.GoogleWorkspaceSso.CommunityRoute := match r with
    | "overview" => .overview
    | "prompts" => .prompts
    | "upgrades" => .upgrades
    | "apps" => .apps
    | "workspace" => .workspace
    | "projects" => .projects
    | "decisions" => .decisions
    | "meetings" => .meetings
    | "admin_finance" => .adminFinance
    | _ => .adminSystem
  if Statera.GoogleWorkspaceSso.allowCommunityRoute isAdmin isCommunity sr then "allow" else "deny"

def checkPromptAutoAssign
    (donorId reqId resetAt win used maxC nowSec : Nat)
    (optIn autoOn allowInt credStored leaseAct comp : Bool) (sensStr : String) : String :=
  let sens : Statera.PromptCommonsSafety.Sensitivity := match sensStr with
    | "public_community" => .publicCommunity
    | "internal_team" => .internalTeam
    | "personal_pii" => .personalPii
    | "art9" => .art9HealthBelief
    | _ => .tier1Strict
  let d : Statera.PromptCommonsSafety.DonorPolicy :=
    ⟨donorId, optIn, autoOn, resetAt, win, used, maxC, allowInt, credStored⟩
  let t : Statera.PromptCommonsSafety.PromptTask :=
    ⟨reqId, sens, true, leaseAct, nowSec + 3600, comp⟩
  if Statera.PromptCommonsSafety.canAutoAssign d t nowSec then "allow" else "deny"

def checkConsolidationSubmit
    (org gh urlOk privReady masterTok : Bool) (visStr : String) : String :=
  let vis : Statera.ConsolidationReleaseSafety.RepoVisibility := match visStr with
    | "public" => .publicRepo
    | "private_collaborator" => .privateCollaborator
    | "private_deploy_key" => .privateDeployKey
    | _ => .forgejoInternal
  if Statera.ConsolidationReleaseSafety.canSubmitProposal ⟨org, gh, urlOk, vis, privReady, masterTok⟩
  then "allow" else "deny"

def checkConsolidationShareApprove (actorStr : String) : String :=
  let actor : Statera.ConsolidationReleaseSafety.ActorRole := match actorStr with
    | "maintainer" => .maintainer | "reviewer" => .reviewer | _ => .volunteer
  if Statera.ConsolidationReleaseSafety.canApprovePrivateShare actor then "allow" else "deny"

end Statera.Oracle
