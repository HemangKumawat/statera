import { useEffect, useState } from 'react';
import { Scale } from 'lucide-react';

interface PublicLegalInfo {
  legal_entity_line: string;
  impressum_url: string;
  datenschutz_url: string;
  bfsg_statement_url: string;
  withdrawal_url: string;
}

export function PublicLegalFooter() {
  const [info, setInfo] = useState<PublicLegalInfo | null>(null);

  useEffect(() => {
    let active = true;
    void fetch('/api/v3/public/legal')
      .then((r) => (r.ok ? r.json() : null))
      .then((d: (PublicLegalInfo & { ok?: boolean }) | null) => {
        if (active && d?.ok) setInfo(d);
      })
      .catch(() => {
        if (active) setInfo(null);
      });
    return () => {
      active = false;
    };
  }, []);

  const entity = info?.legal_entity_line?.trim() || 'Statera';
  const withdrawalHref = info?.withdrawal_url || '/widerruf';

  return (
    <footer
      aria-label="Legal & Consumer Rights"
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
      <nav aria-label="Legal links" style={{ display: 'flex', flexWrap: 'wrap', gap: 14, alignItems: 'center' }}>
        {info?.impressum_url && (
          <a href={info.impressum_url} target="_blank" rel="noopener noreferrer" style={{ color: 'inherit' }}>
            Impressum (§ 5 DDG)
          </a>
        )}
        {info?.datenschutz_url && (
          <a href={info.datenschutz_url} target="_blank" rel="noopener noreferrer" style={{ color: 'inherit' }}>
            Datenschutz (DSGVO)
          </a>
        )}
        {info?.bfsg_statement_url && (
          <a href={info.bfsg_statement_url} target="_blank" rel="noopener noreferrer" style={{ color: 'inherit' }}>
            Barrierefreiheit (BFSG)
          </a>
        )}
        <a
          href={withdrawalHref}
          style={{
            color: 'var(--ink)',
            fontWeight: 600,
            textDecoration: 'underline',
            textUnderlineOffset: 3,
          }}
        >
          Vertrag widerrufen
        </a>
      </nav>
    </footer>
  );
}
