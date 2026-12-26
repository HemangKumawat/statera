import { useEffect, useRef, useState } from 'react';
import { CheckCircle2, Landmark, Mail, Palette, ShieldCheck, Upload, Users } from 'lucide-react';
import type { AppRoute, BootstrapPayload } from '../types';
import { postJson } from '../api';
import { applyBrandTheme } from '../utils/brandTheme';
import { Modal } from './Modal';
import { MailboxSetupModal } from './MailboxSetupModal';

const BRAND_SWATCHES = [
  { name: 'Sage', hex: '#1E5B53' },
  { name: 'Forest', hex: '#2D6A4F' },
  { name: 'Slate', hex: '#2B4C7E' },
  { name: 'Terracotta', hex: '#A64B2A' },
  { name: 'Plum', hex: '#6B3E68' },
  { name: 'Graphite', hex: '#334155' },
];

interface Props {
  open: boolean;
  data: BootstrapPayload;
  onClose: () => void;
  onNavigate: (r: AppRoute) => void;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function SetupWizardModal({ open, data, onClose, onNavigate, onRefresh, onNotify }: Props) {
  const [step, setStep] = useState<1 | 2 | 3 | 4>(1);
  const [orgName, setOrgName] = useState(data.company.name || '');
  const [city, setCity] = useState(data.company.city || '');
  const [brandColor, setBrandColor] = useState(data.company.brand_color || '#1E5B53');
  const [brandLogoUrl, setBrandLogoUrl] = useState(data.company.brand_logo_url || '');
  const [iban, setIban] = useState(data.company.iban || '');
  const [vatId, setVatId] = useState(data.company.vat_id || '');
  const [steuernummer, setSteuernummer] = useState(data.company.steuernummer || '');
  const [beraternummer, setBeraternummer] = useState(data.company.beraternummer || '');
  const [mandantennummer, setMandantennummer] = useState(data.company.mandantennummer || '');
  const [busy, setBusy] = useState(false);
  const [mailModalOpen, setMailModalOpen] = useState(false);
  const hydratedKeyRef = useRef<string>('');

  useEffect(() => {
    if (!open) {
      hydratedKeyRef.current = '';
      return;
    }
    const key = `${data.company.id}`;
    if (hydratedKeyRef.current === key) return;
    hydratedKeyRef.current = key;
    setStep(1);
    setOrgName(data.company.name || '');
    setCity(data.company.city || '');
    setBrandColor(data.company.brand_color || '#1E5B53');
    setBrandLogoUrl(data.company.brand_logo_url || '');
    setIban(data.company.iban || '');
    setVatId(data.company.vat_id || '');
    setSteuernummer(data.company.steuernummer || '');
    setBeraternummer(data.company.beraternummer || '');
    setMandantennummer(data.company.mandantennummer || '');
  }, [open, data.company]);

  const handleClose = () => {
    applyBrandTheme(data.company.brand_color);
    onClose();
  };

  const handleLogoFile = (file?: File) => {
    if (!file) return;
    if (file.size > 240 * 1024) {
      onNotify('Logo file must be under 240 KB (PNG, JPG, WebP, or SVG)', true);
      return;
    }
    const reader = new FileReader();
    reader.onload = () => {
      if (typeof reader.result === 'string') setBrandLogoUrl(reader.result);
    };
    reader.readAsDataURL(file);
  };

  const saveStep1 = async () => {
    setBusy(true);
    try {
      await postJson('/api/v3/company/branding', {
        brand_color: brandColor,
        brand_logo_url: brandLogoUrl,
      });
      if (orgName.trim() && (orgName.trim() !== data.company.name || city.trim() !== (data.company.city ?? ''))) {
        await postJson('/api/v3/onboarding/apply', {
          company_name: orgName.trim(),
          legal_form: data.company.legal_form || 'GmbH',
          vat_id: vatId.trim(),
          iban: iban.trim(),
          city: city.trim(),
        });
      }
      applyBrandTheme(brandColor);
      onNotify('Organization branding saved');
      await onRefresh();
      setStep(2);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setBusy(false);
    }
  };

  const saveStep3 = async () => {
    setBusy(true);
    try {
      await postJson('/api/v3/onboarding/apply', {
        company_name: orgName.trim() || data.company.name,
        legal_form: data.company.legal_form || 'GmbH',
        vat_id: vatId.trim(),
        iban: iban.trim(),
        city: city.trim(),
      });
      await postJson('/api/v3/company/letterhead', {
        city: city.trim(),
        steuernummer: steuernummer.trim(),
        beraternummer: beraternummer.trim(),
        mandantennummer: mandantennummer.trim(),
      });
      onNotify('Bank & Steuerberater details saved');
      await onRefresh();
      setStep(4);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setBusy(false);
    }
  };

  const finishWizard = async () => {
    setBusy(true);
    try {
      await postJson('/api/v3/company/branding', {
        brand_color: brandColor,
        brand_logo_url: brandLogoUrl,
        mark_setup_completed: true,
      });
      applyBrandTheme(brandColor);
      onNotify('Workspace setup complete!');
      await onRefresh();
      onClose();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setBusy(false);
    }
  };

  const activeProfile = data.modules?.active_profile ?? '';
  const allowedRoutes = data.modules?.allowed_routes;
  const canTeam = !allowedRoutes || allowedRoutes.includes('team');
  const canApps = !allowedRoutes || allowedRoutes.includes('apps');
  const roleExamples = activeProfile === 'university-lab-de' || activeProfile.includes('lab') || activeProfile.includes('science')
    ? 'Lab PI, Lab Technician, Researcher, or Admin'
    : activeProfile.startsWith('ngo-') || activeProfile === 'community-chapter-de'
      ? 'Coordinator, Volunteer, Treasurer, or Tax Advisor'
      : activeProfile.startsWith('hospitality-') || Boolean(allowedRoutes?.includes('pos'))
        ? 'Waiter, Kitchen KDS, Manager, or Tax Advisor'
        : 'Manager, Team Member, or Tax Advisor';

  const steps: Array<{ n: 1 | 2 | 3 | 4; label: string }> = [
    { n: 1, label: '1. Brand' },
    { n: 2, label: '2. Mailbox' },
    { n: 3, label: '3. Bank & Tax' },
    { n: 4, label: '4. Team' },
  ];

  return (
    <>
      <Modal
        open={open}
        onClose={handleClose}
        disableEscape={mailModalOpen}
        ariaLabel="Guided Workspace Setup Wizard"
        maxWidth={640}
        testId="setup-wizard-modal"
        title="Guided Workspace Setup"
        subtitle="Configure brand identity, email sync, German tax IDs, and passkey team access in 4 calm steps"
      >
        <div className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(4, minmax(0, 1fr))', gap: 6 }}>
            {steps.map((s) => (
              <button
                key={s.n}
                type="button"
                className={`btn btn-sm ${step === s.n ? 'btn-primary' : ''}`}
                onClick={() => setStep(s.n)}
              >
                {s.label}
              </button>
            ))}
          </div>

          {step === 1 && (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div className="form-grid-2">
                <label style={{ display: 'block' }}>
                  <span className="field-label">Organization Name</span>
                  <input className="input" value={orgName} onChange={(e) => setOrgName(e.target.value)} data-testid="setup-org-name" />
                </label>
                <label style={{ display: 'block' }}>
                  <span className="field-label">City</span>
                  <input className="input" value={city} onChange={(e) => setCity(e.target.value)} placeholder="Berlin" />
                </label>
              </div>
              <div>
                <span className="field-label" style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                  <Palette size={13} /> Brand Accent Color (Sidebar, Public Pages, Invoices &amp; PWA)
                </span>
                <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap', alignItems: 'center', marginTop: 6 }}>
                  {BRAND_SWATCHES.map((sw) => (
                    <button
                      key={sw.hex}
                      type="button"
                      className="btn btn-sm"
                      style={{
                        borderColor: brandColor.toUpperCase() === sw.hex ? sw.hex : 'var(--border)',
                        gap: 6,
                      }}
                      onClick={() => { setBrandColor(sw.hex); applyBrandTheme(sw.hex); }}
                      data-testid={`brand-swatch-${sw.name.toLowerCase()}`}
                    >
                      <span style={{ width: 12, height: 12, borderRadius: 99, background: sw.hex, display: 'inline-block' }} />
                      {sw.name}
                    </button>
                  ))}
                  <input
                    type="color"
                    aria-label="Custom brand color picker"
                    value={/^#[0-9A-Fa-f]{6}$/.test(brandColor) ? brandColor : '#1E5B53'}
                    onChange={(e) => { setBrandColor(e.target.value.toUpperCase()); applyBrandTheme(e.target.value); }}
                    style={{ width: 34, height: 32, padding: 2, borderRadius: 6, border: '1px solid var(--border)', cursor: 'pointer' }}
                  />
                </div>
              </div>
              <div style={{ display: 'flex', gap: 10, alignItems: 'center', flexWrap: 'wrap' }}>
                <label className="btn btn-sm" style={{ cursor: 'pointer' }}>
                  <Upload size={13} /> Upload Logo (PNG / SVG)
                  <input type="file" accept="image/png,image/jpeg,image/webp,image/svg+xml" hidden onChange={(e) => handleLogoFile(e.target.files?.[0])} />
                </label>
                {brandLogoUrl && (
                  <>
                    <img src={brandLogoUrl} alt="Organization logo preview" style={{ height: 32, width: 'auto', borderRadius: 6, border: '1px solid var(--border)', padding: 2 }} />
                    <button type="button" className="btn btn-sm" onClick={() => setBrandLogoUrl('')}>Remove</button>
                  </>
                )}
              </div>
              <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
                <button type="button" className="btn btn-primary" disabled={busy} onClick={() => void saveStep1()} data-testid="setup-step1-next">
                  {busy ? 'Saving…' : 'Save & Continue'}
                </button>
              </div>
            </div>
          )}

          {step === 2 && (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div className="card card-pad" style={{ background: 'var(--surface-2)', display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 12, flexWrap: 'wrap' }}>
                <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
                  <Mail size={18} style={{ color: 'var(--brand)' }} />
                  <div>
                    <div style={{ fontWeight: 700, fontSize: 13.5 }}>
                      {data.transports?.imap_configured ? 'Business Mailbox Connected' : 'Connect Gmail, Microsoft 365, or IONOS'}
                    </div>
                    <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
                      {data.transports?.imap_configured
                        ? `Syncing ${data.transports.email_address || 'active inbox'} & auto-drafting inbound E-Rechnungen`
                        : 'Incoming PDFs and XRechnung/ZUGFeRD XML invoices auto-archive into GoBD Vault & Draft Bills'}
                    </div>
                  </div>
                </div>
                <button type="button" className="btn btn-sm btn-primary" onClick={() => setMailModalOpen(true)}>
                  {data.transports?.imap_configured ? 'Manage Mailbox' : 'Connect Mailbox'}
                </button>
              </div>
              <div style={{ display: 'flex', justifyContent: 'space-between' }}>
                <button type="button" className="btn" onClick={() => setStep(1)}>Back</button>
                <button type="button" className="btn btn-primary" onClick={() => setStep(3)}>Continue to Bank &amp; Tax</button>
              </div>
            </div>
          )}

          {step === 3 && (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div style={{ display: 'flex', alignItems: 'center', gap: 8, fontSize: 12.5, color: 'var(--ink-muted)' }}>
                <Landmark size={15} style={{ color: 'var(--brand)' }} />
                Used automatically on DIN 5008 invoices, SEPA GiroCode QRs, Mahnungen, and DATEV EXTF exports.
              </div>
              <div className="form-grid-2">
                <label style={{ display: 'block' }}>
                  <span className="field-label">Business IBAN</span>
                  <input className="input mono" value={iban} onChange={(e) => setIban(e.target.value)} placeholder="DE89 3704 0044 0532 0130 00" />
                </label>
                <label style={{ display: 'block' }}>
                  <span className="field-label">VAT ID (USt-IdNr.)</span>
                  <input className="input mono" value={vatId} onChange={(e) => setVatId(e.target.value)} placeholder="DE123456789" />
                </label>
              </div>
              <div className="form-grid-3">
                <label style={{ display: 'block' }}>
                  <span className="field-label">Steuernummer</span>
                  <input className="input mono" value={steuernummer} onChange={(e) => setSteuernummer(e.target.value)} placeholder="30/123/45678" />
                </label>
                <label style={{ display: 'block' }}>
                  <span className="field-label">DATEV Berater-Nr.</span>
                  <input className="input mono" value={beraternummer} onChange={(e) => setBeraternummer(e.target.value)} placeholder="1001" />
                </label>
                <label style={{ display: 'block' }}>
                  <span className="field-label">DATEV Mandanten-Nr.</span>
                  <input className="input mono" value={mandantennummer} onChange={(e) => setMandantennummer(e.target.value)} placeholder="20001" />
                </label>
              </div>
              <div style={{ display: 'flex', justifyContent: 'space-between' }}>
                <button type="button" className="btn" onClick={() => setStep(2)}>Back</button>
                <button type="button" className="btn btn-primary" disabled={busy} onClick={() => void saveStep3()}>
                  {busy ? 'Saving…' : 'Save & Continue'}
                </button>
              </div>
            </div>
          )}

          {step === 4 && (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div className="card card-pad" style={{ background: 'var(--surface-2)', display: 'flex', flexDirection: 'column', gap: 8 }}>
                <div style={{ display: 'flex', alignItems: 'center', gap: 8, fontWeight: 700, fontSize: 13.5 }}>
                  <ShieldCheck size={16} style={{ color: 'var(--ok)' }} /> Passkey-First Team &amp; Multi-Device Sync Ready
                </div>
                <div style={{ fontSize: 12.5, color: 'var(--ink-muted)', lineHeight: 1.5 }}>
                  Invite staff by QR code with role-scoped permissions ({roleExamples}), and install Statera as a standalone desktop/mobile app from the Live Sync bar.
                </div>
                <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
                  {canTeam && (
                    <button type="button" className="btn btn-sm" onClick={() => { onClose(); onNavigate('team'); }}>
                      <Users size={13} /> Open Team &amp; Passkey QR Invites
                    </button>
                  )}
                  {canApps && (
                    <button type="button" className="btn btn-sm" onClick={() => { onClose(); onNavigate('apps'); }}>
                      Browse Modular App Store
                    </button>
                  )}
                </div>
              </div>
              <div style={{ display: 'flex', justifyContent: 'space-between' }}>
                <button type="button" className="btn" onClick={() => setStep(3)}>Back</button>
                <button type="button" className="btn btn-primary" disabled={busy} onClick={() => void finishWizard()} data-testid="setup-wizard-finish">
                  <CheckCircle2 size={14} /> {busy ? 'Finishing…' : 'Finish Setup'}
                </button>
              </div>
            </div>
          )}
        </div>
      </Modal>

      <MailboxSetupModal
        open={mailModalOpen}
        onClose={() => setMailModalOpen(false)}
        onRefresh={onRefresh}
        onNotify={onNotify}
      />
    </>
  );
}
