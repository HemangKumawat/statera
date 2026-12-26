import { useEffect, useRef, useState } from 'react';
import { CheckCircle2, FileText, KeyRound, ShieldCheck } from 'lucide-react';
import type { BootstrapPayload } from '../types';
import { postJson } from '../api';
import { browserSupportsWebAuthn, requestPasskeyStepupToken } from '../webauthn';

interface Props {
  data: BootstrapPayload;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function LetterheadAndTotpCard({ data, onRefresh, onNotify }: Props) {
  const ent = data.company_entities.find((c) => c.id === data.company.id);
  const [street, setStreet] = useState(data.company.street ?? ent?.street ?? '');
  const [postalCode, setPostalCode] = useState(data.company.postal_code ?? ent?.postal_code ?? '');
  const [city, setCity] = useState(data.company.city ?? ent?.city ?? '');
  const [legalFooter, setLegalFooter] = useState(data.company.hrb_ref ?? ent?.hrb_ref ?? '');
  const [managingDirector, setManagingDirector] = useState(data.company.managing_director ?? ent?.managing_director ?? '');
  const [registryCourt, setRegistryCourt] = useState(data.company.registry_court ?? ent?.registry_court ?? '');
  const [phone, setPhone] = useState(data.company.phone ?? ent?.phone ?? '');
  const [email, setEmail] = useState(data.company.email ?? ent?.email ?? '');
  const [berater, setBerater] = useState(data.company.beraternummer ?? ent?.beraternummer ?? '');
  const [mandant, setMandant] = useState(data.company.mandantennummer ?? ent?.mandantennummer ?? '');
  const [steuernummer, setSteuernummer] = useState(data.company.steuernummer ?? ent?.steuernummer ?? '');
  const isSkr04 = Boolean(data.company.preset && /skr04|skr42|drittmittel/i.test(data.company.preset));
  const [voucherGl, setVoucherGl] = useState<string>(String(data.company.voucher_liability_account ?? ent?.voucher_liability_account ?? 0));
  const [saving, setSaving] = useState(false);
  const [totpInfo, setTotpInfo] = useState<{ secret_base32: string; otpauth_uri: string; qr_svg?: string } | null>(null);
  const [confirmCode, setConfirmCode] = useState('');
  const [currentCode, setCurrentCode] = useState('');
  const [confirmBusy, setConfirmBusy] = useState(false);
  const [totpBusy, setTotpBusy] = useState(false);
  const totpActive = Boolean(data.company.totp_enrolled || totpInfo);

  const hydratedCompanyRef = useRef<number>(data.company.id);
  useEffect(() => {
    if (hydratedCompanyRef.current === data.company.id) return;
    hydratedCompanyRef.current = data.company.id;
    const curEnt = data.company_entities.find((c) => c.id === data.company.id);
    setStreet(data.company.street ?? curEnt?.street ?? '');
    setPostalCode(data.company.postal_code ?? curEnt?.postal_code ?? '');
    setCity(data.company.city ?? curEnt?.city ?? '');
    setLegalFooter(data.company.hrb_ref ?? curEnt?.hrb_ref ?? '');
    setManagingDirector(data.company.managing_director ?? curEnt?.managing_director ?? '');
    setRegistryCourt(data.company.registry_court ?? curEnt?.registry_court ?? '');
    setPhone(data.company.phone ?? curEnt?.phone ?? '');
    setEmail(data.company.email ?? curEnt?.email ?? '');
    setBerater(data.company.beraternummer ?? curEnt?.beraternummer ?? '');
    setMandant(data.company.mandantennummer ?? curEnt?.mandantennummer ?? '');
    setSteuernummer(data.company.steuernummer ?? curEnt?.steuernummer ?? '');
    setVoucherGl(String(data.company.voucher_liability_account ?? curEnt?.voucher_liability_account ?? 0));
  }, [data.company.id]);

  const saveLetterhead = async (e: React.FormEvent) => {
    e.preventDefault();
    setSaving(true);
    try {
      await postJson('/api/v3/company/letterhead', {
        street: street.trim(),
        postal_code: postalCode.trim(),
        city: city.trim(),
        legal_footer: legalFooter.trim(),
        managing_director: managingDirector.trim(),
        registry_court: registryCourt.trim(),
        phone: phone.trim(),
        email: email.trim(),
        beraternummer: berater.trim(),
        mandantennummer: mandant.trim(),
        steuernummer: steuernummer.trim(),
        voucher_liability_account: Number.parseInt(voucherGl, 10) || 0,
      });
      onNotify('Saved statutory letterhead & tax advisor IDs');
      await onRefresh();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setSaving(false);
    }
  };

  const enrollTotp = async (usePasskey = false) => {
    setTotpBusy(true);
    try {
      const payload: Record<string, string> = {};
      if (usePasskey) {
        payload.stepup_token = await requestPasskeyStepupToken({ action: 'enroll_totp' });
      } else if (totpActive && currentCode.trim()) {
        payload.current_totp_code = currentCode.trim();
      }
      const res = await postJson<{ ok: boolean; secret_base32?: string; otpauth_uri?: string; qr_svg?: string }>(
        '/api/v3/auth/totp/enroll',
        payload
      );
      if (res.secret_base32 && res.otpauth_uri) {
        setTotpInfo({ secret_base32: res.secret_base32, otpauth_uri: res.otpauth_uri, qr_svg: res.qr_svg });
        setConfirmCode('');
        onNotify('Scan the QR code in your authenticator app and enter a 6-digit code below to activate');
      }
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setTotpBusy(false);
    }
  };

  const confirmTotp = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!confirmCode.trim()) return;
    setConfirmBusy(true);
    try {
      await postJson('/api/v3/auth/totp/confirm', { code: confirmCode.trim() });
      setTotpInfo(null);
      setConfirmCode('');
      setCurrentCode('');
      onNotify('Authenticator app verified and activated for dual-control approvals');
      await onRefresh();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setConfirmBusy(false);
    }
  };

  return (
    <div className="kpi-grid">
      <div className="card card-pad col-7">
        <div style={{ display: 'flex', alignItems: 'center', gap: 8, marginBottom: 10 }}>
          <FileText size={16} style={{ color: 'var(--brand)' }} />
          <h3 className="card-title">Statutory Letterhead (§ 35a GmbHG) &amp; Tax Advisor IDs</h3>
        </div>
        <p style={{ margin: '0 0 12px', fontSize: 12.5, color: 'var(--ink-muted)' }}>
          Printed on German invoices &amp; quotes and embedded in DATEV EXTF and ELSTER UStVA exports.
        </p>
        <form onSubmit={(e) => void saveLetterhead(e)} style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          <div className="form-grid-3">
            <label style={{ display: 'block' }}>
              <span className="field-label">Street &amp; Number</span>
              <input className="input" placeholder="Musterstraße 12" value={street} onChange={(e) => setStreet(e.target.value)} />
            </label>
            <label style={{ display: 'block' }}>
              <span className="field-label">Postal Code</span>
              <input className="input mono" placeholder="10115" value={postalCode} onChange={(e) => setPostalCode(e.target.value)} />
            </label>
            <label style={{ display: 'block' }}>
              <span className="field-label">City</span>
              <input className="input" placeholder="Berlin" value={city} onChange={(e) => setCity(e.target.value)} />
            </label>
          </div>
          <div className="form-grid-2">
            <label style={{ display: 'block' }}>
              <span className="field-label">Managing Director / Board (§ 35a GmbHG)</span>
              <input className="input" placeholder="e.g. Max Mustermann" value={managingDirector} onChange={(e) => setManagingDirector(e.target.value)} />
            </label>
            <label style={{ display: 'block' }}>
              <span className="field-label">Registry Court (Registergericht)</span>
              <input className="input" placeholder="e.g. Amtsgericht Charlottenburg" value={registryCourt} onChange={(e) => setRegistryCourt(e.target.value)} />
            </label>
          </div>
          <div className="form-grid-2">
            <label style={{ display: 'block' }}>
              <span className="field-label">Business Phone</span>
              <input className="input" placeholder="+49 30 ..." value={phone} onChange={(e) => setPhone(e.target.value)} />
            </label>
            <label style={{ display: 'block' }}>
              <span className="field-label">Business Email (Letterhead)</span>
              <input className="input" placeholder="info@example.de" value={email} onChange={(e) => setEmail(e.target.value)} />
            </label>
          </div>
          <label style={{ display: 'block' }}>
            <span className="field-label">Commercial Register &amp; Legal Footer (HRB / Vereinsregister)</span>
            <input className="input" placeholder="HRB 12345 B · USt-IdNr. DE..." value={legalFooter} onChange={(e) => setLegalFooter(e.target.value)} />
          </label>
          <div className="form-grid-3">
            <label style={{ display: 'block' }}>
              <span className="field-label">DATEV Beraternummer</span>
              <input className="input mono" placeholder="e.g. 29098" value={berater} onChange={(e) => setBerater(e.target.value)} />
            </label>
            <label style={{ display: 'block' }}>
              <span className="field-label">DATEV Mandantennummer</span>
              <input className="input mono" placeholder="e.g. 10420" value={mandant} onChange={(e) => setMandant(e.target.value)} />
            </label>
            <label style={{ display: 'block' }}>
              <span className="field-label">Finanzamt Steuernummer (ELSTER)</span>
              <input className="input mono" placeholder="e.g. 27/123/45678" value={steuernummer} onChange={(e) => setSteuernummer(e.target.value)} />
            </label>
          </div>
          <label style={{ display: 'block' }}>
            <span className="field-label">Mehrzweckgutschein Liability GL Account (§ 3 Abs. 15 UStG)</span>
            <select className="select" aria-label="Mehrzweckgutschein GL account" value={voucherGl} onChange={(e) => setVoucherGl(e.target.value)}>
              {isSkr04 ? (
                <>
                  <option value="0">Auto (SKR04/SKR42 default: 3272)</option>
                  <option value="3272">3272 — Verbindlichkeiten aus Gutscheinen (SKR04)</option>
                </>
              ) : (
                <>
                  <option value="0">Auto (SKR03 default: 1718)</option>
                  <option value="1718">1718 — Erhaltene Anzahlungen / Gutscheine (SKR03)</option>
                  <option value="1796">1796 — Sonstige Verbindlichkeiten Gutscheine (SKR03)</option>
                </>
              )}
            </select>
          </label>
          <div>
            <button type="submit" className="btn btn-primary btn-sm" disabled={saving}>
              <CheckCircle2 size={13} /> {saving ? 'Saving…' : 'Save Letterhead & Tax IDs'}
            </button>
          </div>
        </form>
      </div>

      <div className="card card-pad col-5" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <KeyRound size={16} style={{ color: 'var(--brand)' }} />
            <h3 className="card-title">Authenticator App (TOTP) for SEPA Approval</h3>
          </div>
          {totpActive && <span className="badge badge-ok">Enrolled</span>}
        </div>
        <p style={{ margin: 0, fontSize: 12.5, color: 'var(--ink-muted)', lineHeight: 1.5 }}>
          Enroll an authenticator app (1Password, Bitwarden, Aegis, or Google Authenticator) to co-sign outbound SEPA transfers with a 6-digit code.
        </p>
        {totpActive && (
          <label style={{ display: 'block' }}>
            <span className="field-label">Current 6-Digit Code (required to rotate)</span>
            <input className="input mono" placeholder="123456" value={currentCode} onChange={(e) => setCurrentCode(e.target.value)} />
          </label>
        )}
        <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
          <button type="button" className="btn btn-sm btn-primary" disabled={totpBusy} onClick={() => void enrollTotp(false)}>
            <ShieldCheck size={13} /> {totpBusy ? 'Generating…' : totpActive ? 'Rotate with 6-Digit Code' : 'Enroll Authenticator App'}
          </button>
          {browserSupportsWebAuthn() && (
            <button type="button" className="btn btn-sm" disabled={totpBusy} onClick={() => void enrollTotp(true)}>
              <KeyRound size={13} /> {totpActive ? 'Rotate with Passkey' : 'Enroll with Passkey Step-Up'}
            </button>
          )}
        </div>
        {totpInfo && (
          <div style={{ padding: 10, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--ok)', fontSize: 12, display: 'flex', flexDirection: 'column', gap: 8 }}>
            <div style={{ fontWeight: 600, color: 'var(--ok)' }}>Scan this QR code, then enter the 6-digit code to activate:</div>
            {totpInfo.qr_svg && (
              <div style={{ padding: 8, background: '#ffffff', borderRadius: 6, width: 'fit-content' }}>
                <img
                  src={`data:image/svg+xml;utf8,${encodeURIComponent(totpInfo.qr_svg)}`}
                  alt="TOTP authenticator QR code"
                  style={{ width: 148, height: 148, display: 'block' }}
                />
              </div>
            )}
            <div className="mono" style={{ wordBreak: 'break-all', fontWeight: 700 }}>{totpInfo.secret_base32}</div>
            <div className="mono" style={{ fontSize: 10.5, color: 'var(--ink-muted)', wordBreak: 'break-all' }}>{totpInfo.otpauth_uri}</div>
            <form onSubmit={(e) => void confirmTotp(e)} style={{ display: 'flex', gap: 6, alignItems: 'center' }}>
              <input className="input mono" aria-label="Confirmation 6-digit authenticator code" placeholder="6-digit code" value={confirmCode} onChange={(e) => setConfirmCode(e.target.value)} style={{ flex: 1 }} />
              <button type="submit" className="btn btn-sm btn-primary" disabled={confirmBusy || confirmCode.trim().length < 6}>
                {confirmBusy ? 'Verifying…' : 'Confirm & Activate'}
              </button>
            </form>
          </div>
        )}
      </div>
    </div>
  );
}
