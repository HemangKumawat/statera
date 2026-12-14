# Troubleshooting, Ground-Truth Verification & Visual Look Checks

## 1. Run Ground-Truth Sensors First
```bash
statera --db <path> doctor                 # Ledger integrity, active modules, banks, CLIs, ops pulse, open agent_notes
statera --db <path> verify                 # Full ML-DSA-65 chain + double-entry balance + external 0600 key check
statera --db <path> agent notes            # Read the live owner/agent task & bug queue
```

## 2. Visual Verification (Headless Browser Look — Zero Desktop Disturbance)
When verifying any UI change or live Statera screen, capture console errors and a screenshot without opening a visible window:
```bash
statera agent look "http://127.0.0.1:18432/?mode=pro&view=trust" --out /tmp/statera-look.png
```
Captures a full-page headless Chromium screenshot for visual layout inspection without opening a visible window.

## 3. Lanyon Spec-to-Proof+Rust Verification (Source Maintainers)
```bash
python3 scripts/lanyon_synth.py --check    # Must report 0 spec<->proof<->Rust drift
bash proof/check.sh                        # Kernel-checks all 46 Lean 4 modules (357 theorems, 0 sorryAx) + Oracle
```

## 4. Closing the Loop
After fixing an issue or shipping a requested tweak, resolve its note with proof:
```bash
statera --db <path> agent notes --resolve <id>
```
