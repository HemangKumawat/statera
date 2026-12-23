import { useEffect, useState } from 'react';
import { Scale } from 'lucide-react';

interface PublicLegalInfo {
  legal_entity_line: string;
  impressum_url: string;
  datenschutz_url: string;
  bfsg_statement_url: string;
  withdrawal_url: string;
}

function safeLegalHref(raw?: string | null): string | null {
  const t = (raw ?? '').trim();
  if (!t || t.startsWith('//') || t.includes('\\') || /[\u0000-\u001f\u007f\s"'<>]/.test(t)) return null;
  if (t.startsWith('/')) return t;
  try {
    const u = new URL(t);
    if ((u.protocol === 'https:' || u.protocol === 'http:') && u.hostname.length > 0 && !u.username && !u.password) {
      return t;
    }
  } catch {
    return null;
  }
  return null;
}

const FOOTER_I18N: Record<string, { region: string; nav: string; impressum: string; privacy: string; bfsg: string; withdraw: string; retry: string; unavailable: string }> = {
  de: { region: 'Rechtliche Hinweise', nav: 'Rechtliche Links', impressum: 'Impressum (§ 5 DDG)', privacy: 'Datenschutz (DSGVO)', bfsg: 'Barrierefreiheit (BFSG)', withdraw: 'Vertrag widerrufen', retry: 'Erneut laden', unavailable: 'Rechtliche Links derzeit nicht geladen' },
  en: { region: 'Legal & Consumer Rights', nav: 'Legal links', impressum: 'Legal Notice (§ 5 DDG)', privacy: 'Privacy Policy (GDPR)', bfsg: 'Accessibility (BFSG)', withdraw: 'Cancel Contract (§ 356a BGB)', retry: 'Retry', unavailable: 'Legal links unavailable' },
  hi: { region: 'कानूनी एवं उपभोक्ता अधिकार', nav: 'कानूनी लिंक', impressum: 'कानूनी सूचना (§ 5 DDG)', privacy: 'गोपनीयता नीति (DSGVO)', bfsg: 'सुगम्यता (BFSG)', withdraw: 'अनुबंध रद्द करें', retry: 'पुनः प्रयास', unavailable: 'कानूनी लिंक लोड नहीं हो सके' },
  ar: { region: 'الإشعارات القانونية وحقوق المستهلك', nav: 'روابط قانونية', impressum: 'بيانات الناشر (§ 5 DDG)', privacy: 'سياسة الخصوصية (DSGVO)', bfsg: 'إمكانية الوصول (BFSG)', withdraw: 'إلغاء العقد (§ 356a BGB)', retry: 'إعادة المحاولة', unavailable: 'تعذر تحميل الروابط القانونية' },
};

export function PublicLegalFooter({ companyId, slug, locale }: { companyId?: number | null; slug?: string; locale?: string } = {}) {
  const [info, setInfo] = useState<PublicLegalInfo | null>(null);
  const [loadFailed, setLoadFailed] = useState(false);
  const [retrySeq, setRetrySeq] = useState(0);
  const tenantQs = (() => {
    const qs = new URLSearchParams(window.location.search);
    const out = new URLSearchParams();
    const cid = companyId && companyId > 0 ? String(companyId) : qs.get('company_id');
    const effSlug = slug?.trim() || qs.get('slug');
    if (cid) out.set('company_id', cid);
    else if (effSlug) out.set('slug', effSlug);
    const s = out.toString();
    return s ? `?${s}` : '';
  })();

  useEffect(() => {
    let active = true;
    const ac = new AbortController();
    setInfo(null);
    setLoadFailed(false);
    void fetch(`/api/v3/public/legal${tenantQs}`, { signal: ac.signal })
      .then((r) => {
        if (!r.ok) throw new Error(`HTTP ${r.status}`);
        return r.json();
      })
      .then((d: (PublicLegalInfo & { ok?: boolean }) | null) => {
        if (active && d?.ok) setInfo(d);
        else if (active) setLoadFailed(true);
      })
      .catch((err) => {
        if (active && !(err instanceof DOMException && err.name === 'AbortError')) {
          setInfo(null);
          setLoadFailed(true);
        }
      });
    return () => {
      active = false;
      ac.abort();
    };
  }, [tenantQs, retrySeq]);

  const entity = info?.legal_entity_line?.trim() || 'Statera';
  const impressumHref = safeLegalHref(info?.impressum_url);
  const datenschutzHref = safeLegalHref(info?.datenschutz_url);
  const bfsgHref = safeLegalHref(info?.bfsg_statement_url);
  const withdrawalBase = safeLegalHref(info?.withdrawal_url) || '/widerruf';
  const withdrawalHref = tenantQs && !withdrawalBase.includes('?') ? `${withdrawalBase}${tenantQs}` : withdrawalBase;

  const locKey = (locale || document.documentElement.lang || 'de').slice(0, 2).toLowerCase();
  const labels = FOOTER_I18N[locKey] ?? FOOTER_I18N.de;

  return (
    <footer
      aria-label={labels.region}
      style={{
        marginTop: 22,
        padding: '12px 16px',
        borderTop: '1px solid var(--border)',
        display: 'flex',
        flexWrap: 'wrap',
        alignItems: 'center',
        justifyContent: 'space-between',
        gap: 10,
        fontSize: 12,
        color: 'var(--ink-muted)',
      }}
    >
      <div style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
        <Scale size={13} />
        <span>{entity}</span>
      </div>
      <nav aria-label={labels.nav} style={{ display: 'flex', flexWrap: 'wrap', gap: 14, alignItems: 'center' }}>
        {loadFailed && (
          <span role="alert" style={{ display: 'inline-flex', alignItems: 'center', gap: 6, color: 'var(--danger)' }}>
            <span>{labels.unavailable}</span>
            <button type="button" className="btn btn-sm" onClick={() => setRetrySeq((n) => n + 1)}>{labels.retry}</button>
          </span>
        )}
        {impressumHref && (
          <a href={impressumHref} target="_blank" rel="noopener noreferrer" style={{ color: 'inherit' }}>
            {labels.impressum}
          </a>
        )}
        {datenschutzHref && (
          <a href={datenschutzHref} target="_blank" rel="noopener noreferrer" style={{ color: 'inherit' }}>
            {labels.privacy}
          </a>
        )}
        {bfsgHref && (
          <a href={bfsgHref} target="_blank" rel="noopener noreferrer" style={{ color: 'inherit' }}>
            {labels.bfsg}
          </a>
        )}
        <a
          href={withdrawalHref}
          target="_blank"
          rel="noopener noreferrer"
          style={{
            color: 'var(--ink)',
            fontWeight: 600,
            textDecoration: 'underline',
            textUnderlineOffset: 3,
          }}
        >
          {labels.withdraw}
        </a>
      </nav>
    </footer>
  );
}
