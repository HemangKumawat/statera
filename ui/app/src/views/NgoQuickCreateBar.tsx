import { useEffect, useState } from 'react';
import { Plus, SlidersHorizontal } from 'lucide-react';
import { parseEurToMinor } from '../api';
import * as ngo from '../api_ngo';

type NgoTab = 'funds' | 'courses' | 'social' | 'outreach' | 'ads' | 'watch';

interface Props {
  tab: NgoTab;
  isEmpty: boolean;
  isDeProd?: boolean;
  onRun: (fn: () => Promise<string>) => void;
}

export function NgoQuickCreateBar({ tab, isEmpty, isDeProd = false, onRun }: Props) {
  const [open, setOpen] = useState(false);
  const [a, setA] = useState('');
  const [b, setB] = useState('');
  const [c, setC] = useState('');
  const [numEur, setNumEur] = useState('5000.00');
  const [sphere, setSphere] = useState<ngo.NgoSphere>('ideell');
  const [kind, setKind] = useState('grant');
  useEffect(() => {
    setKind(tab === 'funds' ? 'grant' : tab === 'social' ? 'channel' : 'quote');
  }, [tab]);

  const submit = (e: React.FormEvent) => {
    e.preventDefault();
    onRun(async () => {
      if (tab === 'funds' && kind === 'member') {
        await ngo.createMember({ full_name: a.trim(), email: b.trim(), tier: c.trim() || 'foerder', annual_dues_cents: parseEurToMinor(numEur) });
        setA(''); setB(''); setC(''); return 'Added NGO member';
      }
      if (tab === 'funds') {
        await ngo.createGrant({ title: a.trim(), funder: b.trim() || 'Public Funder', sphere, restricted: true, budget_cents: parseEurToMinor(numEur), deadline_date: c.trim() || '2027-12-31' });
        setA(''); setB(''); setC(''); return 'Created restricted NGO grant';
      }
      if (tab === 'courses') {
        await ngo.createCourse({ title: a.trim(), zpp_course_id: b.trim() || 'KU-ST-NEW', zpp_certified: true, primary_teacher: c.trim() || 'Lead Teacher', total_units: 8, fee_cents: parseEurToMinor(numEur) });
        setA(''); setB(''); setC(''); return 'Created ZPP § 20 SGB V course';
      }
      if (tab === 'social' && kind === 'group') {
        await ngo.createSocialGroup({ name: a.trim(), platform: b.trim() || 'whatsapp_group', city: c.trim() || 'Berlin', min_cooldown_days: 7, posting_permitted: true, active: true });
        setA(''); setB(''); setC(''); return 'Added community target group';
      }
      if (tab === 'social') {
        await ngo.createSocialChannel({ platform: b.trim() || 'instagram', handle: a.trim(), owner_name: c.trim() || 'Chapter Lead', api_supported: false, auto_approved: false, require_bilingual_de_en: true });
        setA(''); setB(''); setC(''); return 'Added NGO social channel';
      }
      if (tab === 'outreach') {
        await ngo.createChapter({ name: a.trim(), city: b.trim() || 'Berlin', lead_name: c.trim() || 'Coordinator', active_volunteers: 5 });
        setA(''); setB(''); setC(''); return 'Saved NGO chapter';
      }
      if (tab === 'ads') {
        await ngo.createAdGrant({ name: a.trim(), tier: 'google_ad_grants', monthly_budget_cents: parseEurToMinor(numEur), spent_cents: 0, campaign_age_days: 14 });
        setA(''); return 'Created Google Ad Grants campaign';
      }
      if (kind === 'aeo') {
        const slug = a.trim().toLowerCase().replace(/[^a-z0-9-]+/g, '-') || `article-${Date.now()}`;
        await ngo.createAeoArticle({ slug, title: a.trim(), body_markdown: b.trim() || 'Reviewed guidance.', human_reviewed: true, has_helpline_box: true });
        setA(''); setB(''); return 'Created AEO knowledge article';
      }
      if (kind === 'watch') {
        await ngo.createWatchItem({ source: b.trim() || 'press', title: a.trim(), sentiment_side: 'neutral', alert_kind: 'daily_brief' });
        setA(''); setB(''); return 'Logged media watch item';
      }
      if (kind === 'legal') {
        await ngo.createLegalReview({ title: a.trim(), jurisdiction: b.trim() || 'DE', risk_findings: c.trim(), compliance_status: 'open' });
        setA(''); setB(''); setC(''); return 'Opened legal compliance review';
      }
      if (kind === 'device') {
        const now = Math.floor(Date.now() / 1000);
        await ngo.createFieldDevice({ device_name: a.trim(), device_kind: b.trim() || 'kiosk_tablet', location: c.trim() || 'Berlin Center', last_heartbeat_epoch_secs: now, now_epoch_secs: now, stale_threshold_secs: 3600 });
        setA(''); setB(''); setC(''); return 'Registered field device';
      }
      await ngo.createQuote({ author: b.trim() || 'Verified Source', source_title: c.trim() || 'Official Archive', quote_text: a.trim(), language: 'en' });
      setA(''); setB(''); setC(''); return 'Added verified quote to FTS5 library';
    });
  };

  return (
    <div className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 8 }}>
        <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', alignItems: 'center' }}>
          <button type="button" className="btn btn-sm btn-primary" onClick={() => setOpen((v) => !v)}>
            <Plus size={12} /> {open ? 'Hide Quick Add' : `Add ${tab === 'funds' ? 'Grant / Member' : tab === 'courses' ? 'ZPP Course' : tab === 'social' ? 'Channel / Group' : tab === 'outreach' ? 'Chapter' : tab === 'ads' ? 'Ad Grant' : 'Quote / AEO / Watch / Legal / Device'}`}
          </button>
          {isEmpty && !isDeProd && (
            <button type="button" className="btn btn-sm" onClick={() => onRun(async () => { const r = await ngo.seedNgoDemo(); return r.seeded ? 'Seeded starter German SKR42 e.V. demo dataset' : 'Workspace already contains NGO records'; })}>
              <SlidersHorizontal size={12} /> Seed German e.V. Demo Data
            </button>
          )}
        </div>
        {open && (tab === 'funds' || tab === 'social' || tab === 'watch') && (
          <select className="select" style={{ width: 'auto' }} value={kind} onChange={(e) => setKind(e.target.value)}>
            {tab === 'funds' && (<><option value="grant">New Restricted Grant</option><option value="member">New Member (SEPA Dues)</option></>)}
            {tab === 'social' && (<><option value="channel">New Social Channel</option><option value="group">New Target Group</option></>)}
            {tab === 'watch' && (<><option value="quote">Verified Quote</option><option value="aeo">AEO Article</option><option value="watch">Media Watch Item</option><option value="legal">Legal Review</option><option value="device">Field Device</option></>)}
          </select>
        )}
      </div>
      {open && (
        <form onSubmit={submit} style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
          <input className="input" style={{ flex: 1, minWidth: 160 }} required value={a} onChange={(e) => setA(e.target.value)} aria-label="Field input" placeholder={tab === 'social' && kind !== 'group' ? '@handle' : tab === 'watch' && kind === 'quote' ? 'Exact quote text...' : 'Title / Name'} />
          <input className="input" style={{ width: 150 }} value={b} onChange={(e) => setB(e.target.value)} aria-label="Field input" placeholder={tab === 'courses' ? 'ZPP ID (KU-...)' : tab === 'funds' && kind === 'member' ? 'Email' : tab === 'social' ? 'Platform (instagram/wa)' : 'Funder / City / Author'} />
          <input className="input" style={{ width: 150 }} value={c} onChange={(e) => setC(e.target.value)} aria-label="Field input" placeholder={tab === 'courses' ? 'Primary teacher' : tab === 'outreach' ? 'Chapter lead' : 'Owner / Source / Location'} />
          {(tab === 'funds' || tab === 'courses' || tab === 'ads') && (
            <input className="input num" style={{ width: 100 }} value={numEur} onChange={(e) => setNumEur(e.target.value)} aria-label="EUR" placeholder="EUR" />
          )}
          {tab === 'funds' && kind !== 'member' && (
            <select className="select" style={{ width: 145 }} value={sphere} onChange={(e) => setSphere(e.target.value as ngo.NgoSphere)}>
              <option value="ideell">ideell</option><option value="zweckbetrieb">zweckbetrieb</option><option value="vermoegensverwaltung">vermoegensverwaltung</option><option value="wirtschaftlich">wirtschaftlich</option>
            </select>
          )}
          <button type="submit" className="btn btn-sm btn-primary">Save</button>
        </form>
      )}
    </div>
  );
}
