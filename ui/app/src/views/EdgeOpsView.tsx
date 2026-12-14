import type { BootstrapPayload, RoleKey } from '../types';
import { VenueEdgeOpsPanel } from '../components/VenueEdgeOpsPanel';

interface Props {
  data: BootstrapPayload;
  activeRole: RoleKey;
  reorganiseMode?: boolean;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function EdgeOpsView({ data, activeRole, reorganiseMode = false, onNotify }: Props) {
  const venues = Array.from(new Set(data.venues.map((v) => v.venue_name)));
  return (
    <VenueEdgeOpsPanel
      venues={venues}
      activeRole={activeRole}
      reorganiseMode={reorganiseMode}
      onNotify={onNotify}
    />
  );
}
