import type { TasteRuleItem } from '../../types';
import { berlinStamp } from './labels';

interface Props {
  rules: TasteRuleItem[];
  open: boolean;
  busy: boolean;
  onPause: (id: string | number) => void;
  onRestore: (id: string | number) => void;
}

export function TasteRulesPane({ rules, open, busy, onPause, onRestore }: Props) {
  if (!open) return null;
  return (
    <section className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
      <h3 style={{ margin: 0, fontSize: 16, color: 'var(--ink)' }}>What I learned</h3>
      {rules.length === 0 && (
        <p style={{ margin: 0, color: 'var(--ink-secondary)' }}>
          No taste rules yet. Handle similar on an open, reversible item to teach one.
        </p>
      )}
      {rules.map((rule) => {
        const until = berlinStamp(rule.expires_at);
        return (
          <article key={String(rule.id)} style={{ display: 'flex', flexDirection: 'column', gap: 6, borderTop: '1px solid var(--border)', paddingTop: 10 }}>
            <p style={{ margin: 0, color: 'var(--ink)', lineHeight: 1.5 }}>{rule.rule_sentence}</p>
            <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
              <span className="badge badge-ok">{rule.support} support</span>
              <span className="badge badge-warn">{rule.contradict} contradict</span>
              <span className="badge badge-neutral">{rule.applies}/{rule.max_applies} uses</span>
              {until && <span className="badge badge-info">until {until}</span>}
              {rule.quarantined && <span className="badge badge-danger">Paused</span>}
            </div>
            {rule.quarantined ? (
              <button type="button" className="btn" disabled={busy} onClick={() => onRestore(rule.id)}>Restore to Prompt</button>
            ) : (
              <button type="button" className="btn" disabled={busy} onClick={() => onPause(rule.id)}>Pause Rule</button>
            )}
            {rule.quarantine_reason && <p style={{ margin: 0, color: 'var(--ink-secondary)', fontSize: 13 }}>{rule.quarantine_reason}</p>}
          </article>
        );
      })}
    </section>
  );
}
