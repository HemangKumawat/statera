import OracleCore
import OracleOps
import OraclePhase3
import OraclePhase4
import OraclePhase5

/-!
# Statera.Oracle — Direct-Import Executable Lean 4 Differential Reference Oracle

Directly imports all 48 kernel-checked proof modules via `OracleCore`, `OracleOps`,
`OraclePhase3`, `OraclePhase4`, and `OraclePhase5` (zero hand-copied mirror predicates;
any drift between proved theorems and the differential oracle is a compile-time error).
Runs via `LEAN_PATH=proof/.build lean --run proof/Oracle.lean`.
-/

namespace Statera.Oracle

def evalLine (line : String) : String :=
  let parts := line.trimAscii.toString.splitOn "|"
  match parts with
  | ["ledger", d, e, l, sc, ex, deb, cred] =>
      checkLedgerPost (parseBool d) (parseBool e) (parseBool l) (parseBool sc) (parseBool ex)
        (deb.toNat?.getD 0) (cred.toNat?.getD 0)
  | ["stock", a, qty, sl, dl, sc, mc, sq] =>
      checkStockMove (parseBool a) (qty.toNat?.getD 0) (sl.toNat?.getD 0) (dl.toNat?.getD 0)
        (sc.toNat?.getD 0) (mc.toNat?.getD 0) (sq.toNat?.getD 0)
  | ["agent", rev, ca, ma, lm, sim, live, cos, amt, cap] =>
      checkAgentGate (parseBool rev) (parseBool ca) (parseBool ma) (parseBool lm)
        (parseBool sim) (parseBool live) (parseBool cos) (amt.toNat?.getD 0) (cap.toNat?.getD 0)
  | ["idem", seen, bal] => checkIdempotency (parseBool seen) (parseBool bal)
  | ["vat", n19, n7, n0] => checkDeVat (n19.toNat?.getD 0) (n7.toNat?.getD 0) (n0.toNat?.getD 0)
  | ["webhook", hm, sn] => checkWebhook (parseBool hm) (parseBool sn)
  | ["ustva", o19, o7, i19, i7] =>
      checkUstva (o19.toInt?.getD 0) (o7.toInt?.getD 0) (i19.toInt?.getD 0) (i7.toInt?.getD 0)
  | ["commerce", c, inv] => checkCommerceInvoice (parseBool c) (parseBool inv)
  | ["pos", op, de, tse, amt] =>
      checkPosTse (parseBool op) (parseBool de) (parseBool tse) (amt.toNat?.getD 0)
  | ["lock", hl, tl, fl, pd, ht] =>
      checkLockDate (hl.toNat?.getD 0) (tl.toNat?.getD 0) (fl.toNat?.getD 0) (pd.toNat?.getD 0) (parseBool ht)
  | ["reconcile", bo, io, amt, prov] =>
      checkReconcile (bo.toNat?.getD 0) (io.toNat?.getD 0) (amt.toNat?.getD 0) (parseBool prov)
  | ["deprec", base, n] => checkDeprecLast (base.toNat?.getD 0) (n.toNat?.getD 0)
  | ["fifo", rq, rv, tq] => checkFifoTake (rq.toNat?.getD 0) (rv.toNat?.getD 0) (tq.toNat?.getD 0)
  | ["rental", s1, e1, s2, e2] =>
      checkRentalOverlap (s1.toNat?.getD 0) (e1.toNat?.getD 0) (s2.toNat?.getD 0) (e2.toNat?.getD 0)
  | ["json2", tv, tro, mm] => checkPonsJson2 (parseBool tv) (parseBool tro) (parseBool mm)
  | ["crm_send", gd, cp, pr, hc, qw, kp] =>
      checkCrmSend (parseBool gd) (parseBool cp) (parseBool pr) (parseBool hc) (parseBool qw) (parseBool kp)
  | ["crm_goto", v, mv] => checkCrmGoto (v.toNat?.getD 0) (mv.toNat?.getD 0)
  | ["crm_snap", dv, ev, ov] => checkCrmSnapshot (dv.toNat?.getD 0) (ev.toNat?.getD 0) (parseBool ov)
  | ["capi", c, gd, h, sn, rr, p, rv, pq] =>
      checkCapi (parseBool c) (parseBool gd) (parseBool h) (parseBool sn)
        (parseBool rr) (parseBool p) (parseBool rv) (parseBool pq)
  | ["roas", rev, spend] => checkRoas (rev.toNat?.getD 0) (spend.toNat?.getD 0)
  | ["inbox_reply", gd, ca, cp] => checkInboxReply (parseBool gd) (parseBool ca) (parseBool cp)
  | ["sepa", amt, thr, lk, pk, pq] =>
      checkSepaBatch (amt.toNat?.getD 0) (thr.toNat?.getD 0) (parseBool lk) (parseBool pk) (parseBool pq)
  | ["cedar", hp, hf] => checkCedar (parseBool hp) (parseBool hf)
  | ["role_policy", r, a, pv] => checkRolePolicy r a (parseBool pv)
  | ["passkey", st, nx] => checkPasskeyCount (st.toNat?.getD 0) (nx.toNat?.getD 0)
  | ["voucher", bal, amt] => checkVoucherRedeem (bal.toNat?.getD 0) (amt.toNat?.getD 0)
  | ["doc_ingest", sn, ps, pq] => checkDocIngest (parseBool sn) (parseBool ps) (parseBool pq)
  | ["doc_mut", lk, pq, sp] => checkDocMut (parseBool lk) (parseBool pq) (parseBool sp)
  | ["hosp_vat", mode] => checkHospVat mode
  | ["crypto_profile", tls, sig, bak, cve] =>
      checkPqcProfile (parseBool tls) (parseBool sig) (parseBool bak) (parseBool cve)
  | ["bridge", op] => checkBridge op
  | ["ext", ns, sql] => checkExtension ns (parseBool sql)
  | ["pay_webhook", sv, sn, g, f] =>
      checkPayWebhook (parseBool sv) (parseBool sn) (g.toNat?.getD 0) (f.toNat?.getD 0)
  | ["outbox_dispatch", ans, dnd, att, mx] =>
      checkOutboxDispatch (parseBool ans) (parseBool dnd) (att.toNat?.getD 0) (mx.toNat?.getD 0)
  | ["dag_step", dnd, ans, stp, mx] =>
      checkDagStep (parseBool dnd) (parseBool ans) (stp.toNat?.getD 0) (mx.toNat?.getD 0)
  | ["consol", bps, ctrl, amt] =>
      checkConsolidation (bps.toNat?.getD 0) (parseBool ctrl) (amt.toNat?.getD 0)
  | ["cash_vat", g, tv, pa, pn] =>
      checkCashVat (g.toNat?.getD 0) (tv.toNat?.getD 0) (pa.toNat?.getD 0) (pn.toNat?.getD 0)
  | ["fx_reval", oh, nh] =>
      checkFxReval (oh.toNat?.getD 0) (nh.toNat?.getD 0)
  | ["avco", q, tv, aq, av, tq, lc] =>
      checkAvco (q.toNat?.getD 0) (tv.toNat?.getD 0) (aq.toNat?.getD 0) (av.toNat?.getD 0)
        (tq.toNat?.getD 0) (lc.toNat?.getD 0)
  | ["arbzg", w, b, r, h, l] =>
      checkArbzg (w.toNat?.getD 0) (b.toNat?.getD 0) (r.toNat?.getD 0) (h.toNat?.getD 0) (l.toNat?.getD 0)
  | ["minijob", cap, warn, w1, w2] =>
      checkMinijob (cap.toNat?.getD 0) (warn.toNat?.getD 0) (w1.toNat?.getD 0) (w2.toNat?.getD 0)
  | ["tenant_snap", dv, ev, sv, ot, ov] =>
      checkTenantSnap (dv.toNat?.getD 0) (ev.toNat?.getD 0) (parseBool sv) (parseBool ot) (parseBool ov)
  | ["beg_iv", age, iv] =>
      checkBegIv (age.toNat?.getD 0) (parseBool iv)
  | ["bank_feed", bk, sn, amt] =>
      checkBankFeed (parseBool bk) (parseBool sn) (amt.toNat?.getD 0)
  | ["wasm_cap", ns, cap, drp, sig, fl] =>
      checkWasmCap ns cap (parseBool drp) (parseBool sig) (fl.toNat?.getD 0)
  | ["support_otp", act, rc, rs, oc, os, ver, att, mx, now, exp] =>
      checkSupportOtp act (rc.toNat?.getD 0) (rs.toNat?.getD 0) (oc.toNat?.getD 0)
        (os.toNat?.getD 0) (parseBool ver) (att.toNat?.getD 0) (mx.toNat?.getD 0)
        (now.toNat?.getD 0) (exp.toNat?.getD 0)
  | ["support_reply", ai, esc, cl] =>
      checkSupportReply (parseBool ai) (parseBool esc) (parseBool cl)
  | ["login_policy", po, act, enr, val, pk] =>
      checkLoginPolicy (parseBool po) (parseBool act) (parseBool enr) (parseBool val) (parseBool pk)
  | ["passkey_invite", cs, act, now, exp] =>
      checkPasskeyInvite (parseBool cs) (parseBool act) (now.toNat?.getD 0) (exp.toNat?.getD 0)
  | ["webauthn_login_sc", st, nx, sy] =>
      checkWebauthnLoginSc (st.toNat?.getD 0) (nx.toNat?.getD 0) (parseBool sy)
  | ["service_slot", p, mn, mx, bk, mc, ft, no] =>
      checkServiceSlot (p.toNat?.getD 0) (mn.toNat?.getD 0) (mx.toNat?.getD 0)
        (bk.toNat?.getD 0) (mc.toNat?.getD 0) (parseBool ft) (parseBool no)
  | ["waitlist_promote", p, s, w] =>
      checkWaitlistPromote (p.toNat?.getD 0) (s.toNat?.getD 0) (parseBool w)
  | ["delivery_webhook", en, sig, sn] =>
      checkDeliveryWebhook (parseBool en) (parseBool sig) (parseBool sn)
  | ["delivery_settle", g, bps, r, reg] =>
      checkDeliverySettle (g.toNat?.getD 0) (bps.toNat?.getD 0) (r.toNat?.getD 0) reg
  | ["delivery_pause", en, aa, now, p] =>
      checkDeliveryPause (parseBool en) (parseBool aa) (now.toNat?.getD 0) (p.toNat?.getD 0)
  | ["delivery_transition", fs, ts] =>
      checkDeliveryTransition fs ts
  | ["delivery_reconcile", e, a, b] =>
      checkDeliveryReconcile (e.toNat?.getD 0) (a.toNat?.getD 0) (b.toNat?.getD 0)
  | ["omarchy_wf", we, me, sf, uo, dr, c, d, m] =>
      checkOmarchyWorkflow (parseBool we) (parseBool me) (parseBool sf) (parseBool uo) (parseBool dr)
        (c.toNat?.getD 0) (d.toNat?.getD 0) (m.toNat?.getD 0)
  | ["module_gate", r0, me] =>
      checkModuleGate (parseBool r0) (parseBool me)
  | ["calm_mail_route", r, c, i, n] =>
      checkCalmMailRoute r (parseBool c) (parseBool i) (parseBool n)
  | ["effective_passkey", dp, pp, m] =>
      checkEffectivePasskey (parseBool dp) (parseBool pp) (m.toNat?.getD 0)
  | ["google_sso", cfg, st, ew, ev, hd, dm, adm] =>
      checkGoogleSso (parseBool cfg) (parseBool st) (parseBool ew) (parseBool ev)
        (parseBool hd) (parseBool dm) (parseBool adm)
  | ["studio_action", adm, org, act] =>
      checkStudioAction (parseBool adm) (parseBool org) act
  | ["decision_admit", p, s, t1, a9, dst, prv] =>
      checkDecisionAdmit p s (parseBool t1) (parseBool a9) (parseBool dst) (parseBool prv)
  | ["decision_mint", fl, un, conf, dwell, spec, inv, hum, lrn] =>
      checkDecisionMint fl un (conf.toNat?.getD 0) (dwell.toNat?.getD 0) (spec.toNat?.getD 0)
        (parseBool inv) (parseBool hum) (parseBool lrn)
  | ["decision_score", base, up, down, op] =>
      checkDecisionScore (base.toNat?.getD 0) (up.toNat?.getD 0) (down.toNat?.getD 0) (parseBool op)
  | ["consol_promote", cur, tgt, act, ci, lean, vis, soak, pq, idem, snap] =>
      checkConsolidationPromote cur tgt act (parseBool ci) (parseBool lean) (parseBool vis)
        (parseBool soak) (parseBool pq) (parseBool idem) (parseBool snap)
  | ["consol_migrate", ts, last, snap, idem] =>
      checkConsolidationMigrate (ts.toNat?.getD 0) (last.toNat?.getD 0) (parseBool snap) (parseBool idem)
  | ["community_route", adm, comm, r] =>
      checkCommunityRoute (parseBool adm) (parseBool comm) r
  | ["prompt_assign", did, rid, rst, win, usd, mxc, now, opt, aut, alw, crd, lsa, cmp, sens] =>
      checkPromptAutoAssign (did.toNat?.getD 0) (rid.toNat?.getD 0) (rst.toNat?.getD 0)
        (win.toNat?.getD 0) (usd.toNat?.getD 0) (mxc.toNat?.getD 0) (now.toNat?.getD 0)
        (parseBool opt) (parseBool aut) (parseBool alw) (parseBool crd) (parseBool lsa) (parseBool cmp) sens
  | ["consol_submit", org, gh, uok, pr, mt, vis] =>
      checkConsolidationSubmit (parseBool org) (parseBool gh) (parseBool uok)
        (parseBool pr) (parseBool mt) vis
  | ["consol_share_approve", act] =>
      checkConsolidationShareApprove act
  | ["forge_promote", sig, lean, can, cur, nxt, ma, ca, ch] =>
      checkForgePromote (parseBool sig) (parseBool lean) (parseBool can)
        (cur.toNat?.getD 0) (nxt.toNat?.getD 0) (ma.toNat?.getD 0) (ca.toNat?.getD 0) ch
  | ["gutschein_split", bal, f7, d19] =>
      checkGutscheinSplit (bal.toNat?.getD 0) (f7.toNat?.getD 0) (d19.toNat?.getD 0)
  | ["meeting_score", raw] =>
      checkMeetingScorecard (raw.toNat?.getD 0)
  | ["ngo_stipend", k, ytd, amt] =>
      checkNgoStipend k (ytd.toNat?.getD 0) (amt.toNat?.getD 0)
  | ["ota_channel", ch, sev] =>
      checkOtaChannel ch sev
  | ["remote_stream", w, h, fps, bits, rh, r4, hh, h4] =>
      checkRemoteStream (w.toNat?.getD 0) (h.toNat?.getD 0) (fps.toNat?.getD 0) (bits.toNat?.getD 0)
        (parseBool rh) (parseBool r4) (parseBool hh) (parseBool h4)
  | ["temp_lease", isT, hasL, rev, now, frm, unt] =>
      checkTempLease (parseBool isT) (parseBool hasL) (parseBool rev)
        (now.toNat?.getD 0) (frm.toNat?.getD 0) (unt.toNat?.getD 0)
  | ["diag_grant", hasG, rev, now, unt, gs, rs] =>
      checkDiagGrant (parseBool hasG) (parseBool rev) (now.toNat?.getD 0) (unt.toNat?.getD 0) gs rs
  | ["statutory_wage", yr] =>
      checkStatutoryWage (yr.toNat?.getD 0)
  | ["gewst_tax", prof, frei, heb] =>
      checkGermanTaxGewst (prof.toNat?.getD 0) (frei.toNat?.getD 0) (heb.toNat?.getD 0)
  | ["kst_solz", prof] =>
      checkGermanTaxKst (prof.toNat?.getD 0)
  | ["kassenminus", openB, d1, d2] =>
      checkTaxAuditKassenminus (openB.toInt?.getD 0) (d1.toInt?.getD 0) (d2.toInt?.getD 0)
  | ["seq_gaps", a, b, c] =>
      checkTaxAuditGaps (a.toNat?.getD 0) (b.toNat?.getD 0) (c.toNat?.getD 0)
  | _ => "invalid_query"

end Statera.Oracle

def main (args : List String) : IO Unit := do
  match args with
  | [] =>
      let stdin ← IO.getStdin
      let input ← stdin.readToEnd
      for line in input.splitOn "\n" do
        let trimmed := line.trimAscii.toString
        if !trimmed.isEmpty then
          IO.println (Statera.Oracle.evalLine trimmed)
  | queries =>
      for q in queries do
        IO.println (Statera.Oracle.evalLine q)
