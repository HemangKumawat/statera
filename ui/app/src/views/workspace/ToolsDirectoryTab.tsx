import { useMemo, useState } from 'react';
import { Search } from 'lucide-react';
import type { WsTool } from '../../types';
import { ToolCard } from './ToolCard';

type FilterId = 'all' | 'active' | 'apply' | 'oss';

interface Props {
  tools: WsTool[];
  isAdmin: boolean;
  privacy: boolean;
  actorEmail: string;
  onChanged: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

function matches(tool: WsTool, filter: FilterId, query: string): boolean {
  const hay = `${tool.name} ${tool.category} ${tool.offer} ${tool.provider} ${tool.signal_match}`.toLowerCase();
  if (query && !hay.includes(query)) return false;
  const live = tool.status === 'active' || tool.status === 'setting_up';
  if (filter === 'active') return live;
  if (filter === 'apply') return !live && tool.pricing_tier !== 'self_host';
  if (filter === 'oss') return tool.pricing_tier === 'self_host';
  return true;
}

export function ToolsDirectoryTab(props: Props) {
  const [filter, setFilter] = useState<FilterId>('all');
  const [q, setQ] = useState('');
  const query = q.trim().toLowerCase();
  const pills: Array<{ id: FilterId; label: string }> = [
    { id: 'all', label: `All ${props.tools.length}` },
    { id: 'active', label: 'Active' },
    { id: 'apply', label: 'Ready to Apply' },
    { id: 'oss', label: 'Self-Hosted Open Source' },
  ];
  const shown = useMemo(
    () => props.tools.filter((tool) => matches(tool, filter, query)),
    [props.tools, filter, query],
  );

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
      <div className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
          <Search size={16} color="var(--ink-secondary)" />
          <input className="input" aria-label="Search tools" placeholder="Search the 28 tools" value={q} onChange={(e) => setQ(e.target.value)} />
        </div>
        <div className="seg-toggle" role="tablist" aria-label="Tool filters" style={{ flexWrap: 'wrap' }}>
          {pills.map((pill) => (
            <button key={pill.id} type="button" role="tab" aria-selected={filter === pill.id} className={`seg-btn ${filter === pill.id ? 'active' : ''}`} onClick={() => setFilter(pill.id)}>
              {pill.label}
            </button>
          ))}
        </div>
      </div>
      {shown.length === 0 && (
        <div className="card card-pad" style={{ color: 'var(--ink-secondary)' }}>No tool matches that filter.</div>
      )}
      <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(300px, 1fr))', gap: 12 }}>
        {shown.map((tool) => (
          <ToolCard key={tool.id} tool={tool} isAdmin={props.isAdmin} privacy={props.privacy} actorEmail={props.actorEmail} onChanged={props.onChanged} onNotify={props.onNotify} />
        ))}
      </div>
    </div>
  );
}
