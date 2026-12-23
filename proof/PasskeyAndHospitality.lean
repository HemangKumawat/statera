import BankingAndSecurity

/-!
# Statera.PasskeyAndHospitality — Formal Verification of Passkey-Only Authentication,
# Single-Use QR Passkey Invites, W3C WebAuthn L3 Synced/Hardware Sign-Count Safety,
# Granular Hospitality Staff Isolation (`OrderTaker` / `WaiterPos` / `KitchenKds` / `HostDesk`),
# and Hospitality-Grade Table Service Pacing & Waitlist Promotion Invariants.

All 16 theorems are kernel-checked by Lean 4 with zero `sorryAx` and zero warnings.
-/

namespace Statera.PasskeyAndHospitality

open Statera.BankingAndSecurity

inductive LoginMethod where
  | password
  | passkey
  deriving DecidableEq, Repr

inductive LoginOutcome where
  | allow
  | denyPasskeyOnly
  | denyInactive
  | denyNoPasskey
  | denyInvalidAssertion
  deriving DecidableEq, Repr

/-- Passkey-only authentication gate: when `passkeyOnly = true`, password login is
    unconditionally forbidden for every account regardless of role or credentials. -/
def evalLoginPolicy (passkeyOnly userActive passkeyEnrolled assertionValid : Bool)
    (method : LoginMethod) : LoginOutcome :=
  match method with
  | .password =>
      if passkeyOnly then .denyPasskeyOnly
      else if !userActive then .denyInactive
      else if !assertionValid then .denyInvalidAssertion
      else .allow
  | .passkey =>
      if !userActive then .denyInactive
      else if !passkeyEnrolled then .denyNoPasskey
      else if !assertionValid then .denyInvalidAssertion
      else .allow

inductive InviteOutcome where
  | allowEnroll
  | denyConsumed
  | denyExpired
  | denyInactive
  deriving DecidableEq, Repr

/-- Single-use QR passkey enrollment invite validation. -/
def evalPasskeyInvite (consumed userActive : Bool) (nowSecs expiresSecs : Nat) : InviteOutcome :=
  if consumed then .denyConsumed
  else if nowSecs ≥ expiresSecs then .denyExpired
  else if !userActive then .denyInactive
  else .allowEnroll

/-- W3C WebAuthn L3 §7.2 login sign-count verifier:
    - Synced platform passkeys (iCloud Keychain, Google Password Manager, Bitwarden) emit `0`
      on every login and are allowed ONLY when `allowSyncedZero = true` and `stored == 0 ∧ next == 0`.
    - Any hardware authenticator with non-zero counter strictly enforces `stored < next`.
    - Counter rollback (`next < stored`) is ALWAYS rejected. -/
def checkWebauthnLoginSignCount (storedCount newCount : Nat) (allowSyncedZero : Bool) : Bool :=
  if allowSyncedZero && storedCount == 0 && newCount == 0 then true
  else newCount > storedCount

inductive ServiceSlotOutcome where
  | admitted
  | rejectedPartySize
  | rejectedPacingFull
  | rejectedNoTable
  | rejectedOverlap
  deriving DecidableEq, Repr

/-- Hospitality-grade dining service slot admission: enforces configurable party size bounds
    (no surprise min-party-5 lock-in), kitchen arrival pacing cap per 30-min slot,
    table capacity fit (single or combined table), and non-overlapping reservation guard. -/
def admitServiceSlot (partySize minParty maxParty slotBookedCovers maxCoversPerSlot : Nat)
    (tableFits noOverlap : Bool) : ServiceSlotOutcome :=
  if partySize == 0 || partySize < minParty || partySize > maxParty then .rejectedPartySize
  else if slotBookedCovers + partySize > maxCoversPerSlot then .rejectedPacingFull
  else if !tableFits then .rejectedNoTable
  else if !noOverlap then .rejectedOverlap
  else .admitted

inductive WaitlistPromoteOutcome where
  | promote
  | denyNotWaiting
  | denyZeroParty
  | denyExceedsSeats
  deriving DecidableEq, Repr

/-- Automatic waitlist promotion gate when a dining table pays & clears (`free`) or cancels. -/
def decideWaitlistPromotion (waitlistPartySize freedTableSeats : Nat)
    (waitlistStillWaiting : Bool) : WaitlistPromoteOutcome :=
  if !waitlistStillWaiting then .denyNotWaiting
  else if waitlistPartySize == 0 then .denyZeroParty
  else if waitlistPartySize > freedTableSeats then .denyExceedsSeats
  else .promote

/-- Progressive Passkey Auto-Seal (Zero-Wall Open-Kitchen → Auto-Lock on First Master/Chef Passkey):
    - While `masterPasskeys == 0` in non-`de_prod` setup/demo mode, passkey-only stays unsealed
      (`false`) so strangers and new restaurant owners hit zero cold-boot enrollment wall.
    - The exact instant the first Master/Owner/Chef account registers a passkey
      (`masterPasskeys > 0`), passkey-only enforcement automatically seals (`true`).
    - In `de_prod`, passkey-only is enforced if `masterPasskeys > 0` OR `policyPasskeyOnly = true`. -/
def effectivePasskeyOnly (deProd policyPasskeyOnly : Bool) (masterPasskeys : Nat) : Bool :=
  if masterPasskeys > 0 then true
  else if deProd then policyPasskeyOnly
  else false

-- ============================================================================
-- 16 Kernel-Checked Theorems (Zero sorryAx)
-- ============================================================================

theorem open_kitchen_before_master_passkey (policy : Bool) :
    effectivePasskeyOnly false policy 0 = false := by
  rfl

theorem auto_seals_on_first_master_passkey (deProd policy : Bool) (n : Nat) (h : n > 0) :
    effectivePasskeyOnly deProd policy n = true := by
  unfold effectivePasskeyOnly
  simp [h]

theorem auto_seal_blocks_password_login (deProd policy active enrolled valid : Bool)
    (n : Nat) (h : n > 0) :
    evalLoginPolicy (effectivePasskeyOnly deProd policy n) active enrolled valid .password =
      .denyPasskeyOnly := by
  rw [auto_seals_on_first_master_passkey deProd policy n h]
  rfl

theorem auto_seal_is_monotone (deProd policy : Bool) (n m : Nat) (h : n > 0) (hle : n ≤ m) :
    effectivePasskeyOnly deProd policy m = true := by
  have hm : m > 0 := Nat.lt_of_lt_of_le h hle
  exact auto_seals_on_first_master_passkey deProd policy m hm

theorem passkey_only_forbids_password_login (active enrolled valid : Bool) :
    evalLoginPolicy true active enrolled valid .password = .denyPasskeyOnly := by
  rfl

theorem passkey_login_allow_requires_all_guards (po active enrolled valid : Bool)
    (hAllow : evalLoginPolicy po active enrolled valid .passkey = .allow) :
    active = true ∧ enrolled = true ∧ valid = true := by
  cases active <;> cases enrolled <;> cases valid <;> simp [evalLoginPolicy] at hAllow
  exact ⟨rfl, rfl, rfl⟩

theorem invite_replay_always_denied (active : Bool) (nowSecs expiresSecs : Nat) :
    evalPasskeyInvite true active nowSecs expiresSecs = .denyConsumed := by
  rfl

theorem invite_expired_always_denied (active : Bool) (nowSecs expiresSecs : Nat)
    (hExp : nowSecs ≥ expiresSecs) :
    evalPasskeyInvite false active nowSecs expiresSecs = .denyExpired := by
  simp [evalPasskeyInvite, hExp]

theorem webauthn_login_rejects_counter_rollback (stored next : Nat) (sync : Bool)
    (hDrop : next < stored) :
    checkWebauthnLoginSignCount stored next sync = false := by
  unfold checkWebauthnLoginSignCount
  have hNe : stored ≠ 0 := by omega
  have hNotGt : ¬ (next > stored) := by omega
  simp [hNe, hNotGt]

theorem webauthn_login_nonzero_replay_always_rejected (stored next : Nat) (sync : Bool)
    (hPos : stored > 0) (hLe : next ≤ stored) :
    checkWebauthnLoginSignCount stored next sync = false := by
  unfold checkWebauthnLoginSignCount
  have hNe : stored ≠ 0 := by omega
  have hNotGt : ¬ (next > stored) := by omega
  simp [hNe, hNotGt]

theorem order_taker_cannot_checkout_void_or_read_ledger (pv : Bool) :
    evalRolePolicy .orderTaker .ringPos pv = .deny ∧
    evalRolePolicy .orderTaker .voidPosItem pv = .deny ∧
    evalRolePolicy .orderTaker .readLedger pv = .deny ∧
    evalRolePolicy .orderTaker .mutateLedger pv = .deny ∧
    evalRolePolicy .orderTaker .editCrm pv = .deny ∧
    evalRolePolicy .orderTaker .exportPii pv = .deny := by
  cases pv <;> decide

theorem kitchen_kds_cannot_checkout_book_or_read_ledger (pv : Bool) :
    evalRolePolicy .kitchenKds .takeOrder pv = .deny ∧
    evalRolePolicy .kitchenKds .ringPos pv = .deny ∧
    evalRolePolicy .kitchenKds .bookTable pv = .deny ∧
    evalRolePolicy .kitchenKds .readLedger pv = .deny ∧
    evalRolePolicy .kitchenKds .editCrm pv = .deny := by
  cases pv <;> decide

theorem host_desk_cannot_take_order_checkout_or_read_ledger (pv : Bool) :
    evalRolePolicy .hostDesk .takeOrder pv = .deny ∧
    evalRolePolicy .hostDesk .ringPos pv = .deny ∧
    evalRolePolicy .hostDesk .voidPosItem pv = .deny ∧
    evalRolePolicy .hostDesk .readLedger pv = .deny ∧
    evalRolePolicy .hostDesk .editCrm pv = .deny := by
  cases pv <;> decide

theorem waiter_pos_cannot_read_ledger_or_mutate_gl (pv : Bool) :
    evalRolePolicy .waiterPos .readLedger pv = .deny ∧
    evalRolePolicy .waiterPos .mutateLedger pv = .deny ∧
    evalRolePolicy .waiterPos .editCrm pv = .deny ∧
    evalRolePolicy .waiterPos .exportPii pv = .deny := by
  cases pv <;> decide

theorem pacing_overflow_always_rejected (party minP maxP booked maxCov : Nat)
    (fits noOv : Bool) (hMin : party ≥ minP) (hMax : party ≤ maxP) (hPos : party > 0)
    (hOver : booked + party > maxCov) :
    admitServiceSlot party minP maxP booked maxCov fits noOv = .rejectedPacingFull := by
  unfold admitServiceSlot
  have hNe0 : party ≠ 0 := by omega
  have hNotLt : ¬ (party < minP) := by omega
  have hNotGt : ¬ (party > maxP) := by omega
  simp [hNe0, hNotLt, hNotGt, hOver]

theorem waitlist_promotion_never_exceeds_table_seats (party seats : Nat) (waiting : Bool)
    (hOk : decideWaitlistPromotion party seats waiting = .promote) :
    waiting = true ∧ party > 0 ∧ party ≤ seats := by
  unfold decideWaitlistPromotion at hOk
  split at hOk
  · contradiction
  · split at hOk
    · contradiction
    · split at hOk
      · contradiction
      · rename_i hW h0 hGt
        have hWt : waiting = true := by cases waiting <;> simp_all
        have hPos : party > 0 := by
          have hNe : party ≠ 0 := by simpa using h0
          omega
        exact ⟨hWt, hPos, Nat.le_of_not_lt hGt⟩

#print axioms open_kitchen_before_master_passkey
#print axioms auto_seals_on_first_master_passkey
#print axioms auto_seal_blocks_password_login
#print axioms auto_seal_is_monotone
#print axioms passkey_only_forbids_password_login
#print axioms passkey_login_allow_requires_all_guards
#print axioms invite_replay_always_denied
#print axioms invite_expired_always_denied
#print axioms webauthn_login_rejects_counter_rollback
#print axioms webauthn_login_nonzero_replay_always_rejected
#print axioms order_taker_cannot_checkout_void_or_read_ledger
#print axioms kitchen_kds_cannot_checkout_book_or_read_ledger
#print axioms host_desk_cannot_take_order_checkout_or_read_ledger
#print axioms waiter_pos_cannot_read_ledger_or_mutate_gl
#print axioms pacing_overflow_always_rejected
#print axioms waitlist_promotion_never_exceeds_table_seats

end Statera.PasskeyAndHospitality
