import { useState } from 'react';
import { Link2 } from 'lucide-react';
import { postJson } from '../../api';

interface Props {
  onConnected: () => void;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function SocialBridgeConnectForm({ onConnected, onNotify }: Props) {
  const [apiKey, setApiKey] = useState('');
  const [endpointUrl, setEndpointUrl] = useState('');
  const [integrationId, setIntegrationId] = useState('');
  const [busy, setBusy] = useState(false);

  const connect = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!apiKey.trim() || !endpointUrl.trim()) return;
    setBusy(true);
    try {
      await postJson('/api/v3/social-autopilot/bridge', {
        api_key: apiKey.trim(),
        endpoint_url: endpointUrl.trim(),
        integration_id: integrationId.trim(),
      });
      setApiKey('');
      onNotify('Social publishing bridge connected in local encrypted vault');
      onConnected();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setBusy(false);
    }
  };

  return (
    <details style={{ fontSize: 12, paddingTop: 6, borderTop: '1px solid var(--border)' }}>
      <summary style={{ cursor: 'pointer', color: 'var(--ink-muted)', fontWeight: 600 }}>
        <Link2 size={12} style={{ verticalAlign: 'middle', marginInlineEnd: 4 }} /> Connect Live Social Publishing Bridge
      </summary>
      <form onSubmit={(e) => void connect(e)} style={{ display: 'flex', flexDirection: 'column', gap: 6, marginTop: 8 }}>
        <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr auto', gap: 6 }}>
          <input className="input mono" aria-label="Social bridge endpoint URL" placeholder="https://social-bridge.example.org/public/v1/posts" value={endpointUrl} onChange={(e) => setEndpointUrl(e.target.value)} required />
          <input className="input mono" type="password" aria-label="Social bridge API key" placeholder="Bridge API Key (vault)" value={apiKey} onChange={(e) => setApiKey(e.target.value)} required />
          <button type="submit" className="btn btn-sm btn-primary" disabled={busy || !apiKey.trim() || !endpointUrl.trim()}>{busy ? 'Saving…' : 'Connect'}</button>
        </div>
        <details style={{ fontSize: 11.5 }}>
          <summary style={{ cursor: 'pointer', color: 'var(--ink-muted)' }}>Advanced: integration ID</summary>
          <input className="input mono" style={{ marginTop: 6 }} aria-label="Social bridge integration ID" placeholder="Integration ID (optional)" value={integrationId} onChange={(e) => setIntegrationId(e.target.value)} />
        </details>
      </form>
    </details>
  );
}
