import type { WsQuietItem } from '../../types';

export function QuietHygieneTab({ items }: { items: WsQuietItem[] }) {
  if (items.length === 0) {
    return (
      <div className="card card-pad" style={{ color: 'var(--ink-secondary)', lineHeight: 1.5 }}>
        Nothing quiet needs a follow-up. This list stays visible only to the owner.
      </div>
    );
  }
  return (
    <div className="card">
      <div className="card-head"><h3 className="card-title">Quiet hygiene</h3></div>
      <div className="table-wrap">
        <table className="data-table">
          <thead>
            <tr><th>Account</th><th>Flag</th><th>Follow-up</th></tr>
          </thead>
          <tbody>
            {items.map((item, i) => (
              <tr key={`${item.account}-${item.flag}-${i}`}>
                <td style={{ color: 'var(--ink)' }}>{item.account || 'Unknown account'}</td>
                <td><span className="badge badge-warn">{item.flag || 'note'}</span></td>
                <td style={{ color: 'var(--ink)' }}>
                  {item.detail}
                  {item.suggested_step ? ` ${item.suggested_step}` : ''}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}
