import { useState } from 'react';
import { Monitor, Radio } from 'lucide-react';
import type { BootstrapPayload, RoleKey } from '../types';
import { RemoteDeskKvmPanel } from '../components/RemoteDeskKvmPanel';
import { VenueEdgeOpsPanel } from '../components/VenueEdgeOpsPanel';

interface Props {
  data: BootstrapPayload;
  activeRole: RoleKey;
  reorganiseMode?: boolean;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function EdgeOpsView({ data, activeRole, reorganiseMode = false, onNotify }: Props) {
  const [tab, setTab] = useState<'cctv_wifi' | 'remote_kvm'>('cctv_wifi');
  const venues = Array.from(new Set(data.venues.map((v) => v.venue_name)));
  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
      <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
        <button
          type="button"
          className={`btn btn-sm ${tab === 'cctv_wifi' ? 'btn-primary' : ''}`}
          onClick={() => setTab('cctv_wifi')}
        >
          <Radio size={14} /> CCTV &amp; Wi-Fi
        </button>
        <button
          type="button"
          className={`btn btn-sm ${tab === 'remote_kvm' ? 'btn-primary' : ''}`}
          onClick={() => setTab('remote_kvm')}
        >
          <Monitor size={14} /> Remote Desk &amp; IP-KVM (4K 240Hz HDR10)
        </button>
      </div>
      {tab === 'cctv_wifi' ? (
        <VenueEdgeOpsPanel
          venues={venues}
          activeRole={activeRole}
          reorganiseMode={reorganiseMode}
          onNotify={onNotify}
        />
      ) : (
        <RemoteDeskKvmPanel venues={venues} activeRole={activeRole} onNotify={onNotify} />
      )}
    </div>
  );
}
