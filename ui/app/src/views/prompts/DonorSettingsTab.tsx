import { useEffect, useState } from 'react';
import { Clock, Play, Save } from 'lucide-react';
import type { PromptDonorConfig } from '../../types';
import { postJson } from '../../api';

interface Props {
  donor: PromptDonorConfig;
  nowSec: number;
  onChanged: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

function toDatetimeLocal(unixSec: number): string {
  if (!unixSec) return '';
  const d = new Date(unixSec * 1000);
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

function fromDatetimeLocal(value: string): number {
  if (!value) return 0;
  const ms = Date.parse(value);
  return Number.isFinite(ms) ? Math.floor(ms / 1000) : 0;
}

function formatCountdown(secondsLeft: number): string {
  if (secondsLeft <= 0) return 'Reset time reached or not set';
  const days = Math.floor(secondsLeft / 86400);
  const hrs = Math.floor((secondsLeft % 86400) / 3600);
  const mins = Math.floor((secondsLeft % 3600) / 60);
  if (days > 0) return `${days}d ${hrs}h left until reset`;
  return `${hrs}h ${mins}m left until reset`;
}

export function DonorSettingsTab({ donor, nowSec, onChanged, onNotify }: Props) {
  const [optedIn, setOptedIn] = useState(donor.opted_in);
  const [autoDistribute, setAutoDistribute] = useState(donor.auto_distribute);
  const [resetAtSec, setResetAtSec] = useState(donor.reset_at_sec);
  const [windowHours, setWindowHours] = useState(Math.max(1, Math.round((donor.window_sec || 86400) / 3600)));
  const [maxPerCycle, setMaxPerCycle] = useState(donor.max_per_cycle || 3);
  const [allowInternal, setAllowInternal] = useState(donor.allow_internal);
  const [toolsCsv, setToolsCsv] = useState(donor.tools_csv);
  const [notes, setNotes] = useState(donor.notes);
  const [saving, setSaving] = useState(false);
  const [distributing, setDistributing] = useState(false);

  useEffect(() => {
    setOptedIn(donor.opted_in);
    setAutoDistribute(donor.auto_distribute);
    setResetAtSec(donor.reset_at_sec);
    setWindowHours(Math.max(1, Math.round((donor.window_sec || 86400) / 3600)));
    setMaxPerCycle(donor.max_per_cycle || 3);
    setAllowInternal(donor.allow_internal);
    setToolsCsv(donor.tools_csv);
    setNotes(donor.notes);
  }, [donor]);

  const secsLeft = resetAtSec > nowSec ? resetAtSec - nowSec : 0;
  const windowSec = windowHours * 3600;
  const windowOpenPreview = optedIn && autoDistribute && secsLeft > 0 && secsLeft <= windowSec;

  function applyPreset(hoursFromNow: number) {
    setOptedIn(true);
    setAutoDistribute(true);
    setResetAtSec(Math.floor(Date.now() / 1000) + hoursFromNow * 3600);
  }

  async function save(e: React.FormEvent) {
    e.preventDefault();
    setSaving(true);
    try {
      await postJson('/api/v3/prompts/donor', {
        opted_in: optedIn,
        auto_distribute: autoDistribute,
        reset_at_sec: resetAtSec,
        window_sec: windowSec,
        max_per_cycle: maxPerCycle,
        allow_internal: allowInternal,
        tools_csv: toolsCsv.trim(),
        notes: notes.trim(),
        reset_cycle_counter: false,
      });
      onNotify('Spare AI capacity settings saved.');
      await onChanged();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : 'Could not save capacity settings', true);
    } finally {
      setSaving(false);
    }
  }

  async function runDistribute() {
    setDistributing(true);
    try {
      const res = await postJson<{ assigned_count: number; expired_requeued: number }>(
        '/api/v3/prompts/distribute',
        { max_assignments: 25 }
      );
      onNotify(
        `Distribution checked: ${res.assigned_count} assigned, ${res.expired_requeued} expired leases returned.`
      );
      await onChanged();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : 'Distribution check failed', true);
    } finally {
      setDistributing(false);
    }
  }

  return (
    <form
      onSubmit={(e) => void save(e)}
      className="card card-pad"
      style={{ display: 'flex', flexDirection: 'column', gap: 14, maxWidth: 760 }}
    >
      <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
        <h3 style={{ margin: 0, fontSize: 17, color: 'var(--ink)' }}>My Spare AI Capacity</h3>
        <p style={{ margin: 0, fontSize: 13, color: 'var(--ink-secondary)', lineHeight: 1.5 }}>
          Your AI subscriptions and keys never leave your own computer. Turn this on to receive pending mega-prompts
          automatically right before your allowance resets.
        </p>
      </div>

      <div
        style={{
          background: 'var(--surface-2)',
          border: '1px solid var(--border)',
          borderRadius: 10,
          padding: '10px 14px',
          display: 'flex',
          justifyContent: 'space-between',
          alignItems: 'center',
          gap: 10,
          flexWrap: 'wrap',
        }}
      >
        <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
          <Clock size={16} />
          <strong style={{ fontSize: 13.5, color: 'var(--ink)' }}>{formatCountdown(secsLeft)}</strong>
        </div>
        <span className={`badge ${windowOpenPreview ? 'badge-ok' : ''}`}>
          {windowOpenPreview
            ? `Auto-distribution OPEN (within ${windowHours}h of reset)`
            : optedIn && autoDistribute
              ? `Quiet until ${windowHours}h before reset`
              : 'Auto-distribution paused'}
        </span>
      </div>

      <label style={{ display: 'flex', alignItems: 'center', gap: 8, fontSize: 14, fontWeight: 500, cursor: 'pointer' }}>
        <input type="checkbox" checked={optedIn} onChange={(e) => setOptedIn(e.target.checked)} />
        Enable spare AI capacity sharing on my dashboard
      </label>

      <label style={{ display: 'flex', alignItems: 'center', gap: 8, fontSize: 13.5, cursor: 'pointer' }}>
        <input
          type="checkbox"
          checked={autoDistribute}
          disabled={!optedIn}
          onChange={(e) => setAutoDistribute(e.target.checked)}
        />
        Auto-distribute heavy mega-prompts to me before my allowance resets
      </label>

      <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
        <label htmlFor="donor-reset-at" style={{ fontSize: 12.5, fontWeight: 600, color: 'var(--ink-secondary)' }}>
          When does your AI credit allowance reset next?
        </label>
        <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap', alignItems: 'center' }}>
          <input
            id="donor-reset-at"
            type="datetime-local"
            className="input"
            style={{ maxWidth: 260 }}
            value={toDatetimeLocal(resetAtSec)}
            onChange={(e) => setResetAtSec(fromDatetimeLocal(e.target.value))}
          />
          <button type="button" className="btn btn-sm" onClick={() => applyPreset(12)}>
            +12h (Window Open Now)
          </button>
          <button type="button" className="btn btn-sm" onClick={() => applyPreset(24)}>
            +24h
          </button>
          <button type="button" className="btn btn-sm" onClick={() => applyPreset(168)}>
            +7 days (Weekly)
          </button>
          <button type="button" className="btn btn-sm" onClick={() => applyPreset(720)}>
            +30 days (Monthly)
          </button>
        </div>
      </div>

      <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(220px, 1fr))', gap: 12 }}>
        <label style={{ display: 'flex', flexDirection: 'column', gap: 6, fontSize: 12.5, color: 'var(--ink-secondary)' }}>
          Auto-distribute how long before reset?
          <select
            className="input"
            value={windowHours}
            onChange={(e) => setWindowHours(Number(e.target.value))}
          >
            <option value={6}>6 hours before reset</option>
            <option value={12}>12 hours before reset</option>
            <option value={24}>24 hours (1 day before reset)</option>
            <option value={48}>48 hours (2 days before reset)</option>
          </select>
        </label>

        <label style={{ display: 'flex', flexDirection: 'column', gap: 6, fontSize: 12.5, color: 'var(--ink-secondary)' }}>
          Max prompts assigned per reset cycle (used: {donor.used_in_cycle})
          <input
            type="number"
            min={1}
            max={50}
            className="input"
            value={maxPerCycle}
            onChange={(e) => setMaxPerCycle(Math.max(1, Math.min(50, Number(e.target.value) || 1)))}
          />
        </label>
      </div>

      <label style={{ display: 'flex', flexDirection: 'column', gap: 6, fontSize: 12.5, color: 'var(--ink-secondary)' }}>
        My AI tools / strengths
        <input
          type="text"
          className="input"
          placeholder="e.g. Claude Max, Gemini Ultra, Grok, Local Qwen"
          value={toolsCsv}
          onChange={(e) => setToolsCsv(e.target.value)}
        />
      </label>

      <label style={{ display: 'flex', flexDirection: 'column', gap: 6, fontSize: 12.5, color: 'var(--ink-secondary)' }}>
        Optional note for the team
        <input
          type="text"
          className="input"
          placeholder="e.g. Happy to run deep research or German translation batches"
          value={notes}
          onChange={(e) => setNotes(e.target.value)}
        />
      </label>

      <label style={{ display: 'flex', alignItems: 'center', gap: 8, fontSize: 13, cursor: 'pointer' }}>
        <input
          type="checkbox"
          checked={allowInternal}
          onChange={(e) => setAllowInternal(e.target.checked)}
        />
        Also receive prompts marked Internal team only
      </label>

      <div style={{ display: 'flex', gap: 10, flexWrap: 'wrap', paddingTop: 4 }}>
        <button type="submit" className="btn btn-primary" disabled={saving}>
          <Save size={14} /> {saving ? 'Saving...' : 'Save Capacity Settings'}
        </button>
        <button
          type="button"
          className="btn"
          disabled={distributing}
          onClick={() => void runDistribute()}
        >
          <Play size={14} /> {distributing ? 'Checking...' : 'Run Auto-Distribution Check Now'}
        </button>
      </div>
    </form>
  );
}
