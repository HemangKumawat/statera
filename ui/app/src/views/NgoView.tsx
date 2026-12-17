import { type FormEvent, type ReactNode, useCallback, useEffect, useState } from 'react';
import {
  AlertTriangle, Building2, CheckCircle2, Coins, Cpu, FileText, GraduationCap,
  Lock, Megaphone, RefreshCw, Scale, Search, Send, Share2, ShieldCheck, SlidersHorizontal,
} from 'lucide-react';
import { fmtEur, parseEurToMinor } from '../api';
import * as ngo from '../api_ngo';
import { NgoQuickCreateBar } from './NgoQuickCreateBar';

type NgoTab = 'funds' | 'courses' | 'social' | 'outreach' | 'ads' | 'watch';
const SPHERES: Array<[ngo.NgoSphere, string]> = [
  ['ideell', 'Ideell (Tax-Exempt)'], ['vermoegensverwaltung', 'Vermögensverwaltung'],
  ['zweckbetrieb', 'Zweckbetrieb (Purpose)'], ['wirtschaftlich', 'Wirtschaftlich (Commercial)'],
];
const COL = { display: 'flex', flexDirection: 'column', gap: 8 } as const;
const ROW = { display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 } as const;
const MUTED = { fontSize: 12, color: 'var(--ink-muted)' } as const;
const grd = (cols: string) => ({ display: 'grid', gridTemplateColumns: cols, gap: 6 });
const settled = <T,>(r: PromiseSettledResult<T>, fb: T): T => (r.status === 'fulfilled' ? r.value : fb);
const pctOf = (a: number, b: number): number => (b > 0 ? Math.min(100, Math.round((a * 100) / b)) : 0);
const B = ({ v, c }: { v: string; c?: string }) => <span className={`badge ${c ?? ngo.ngoOutcomeBadge(v)}`}>{v}</span>;
const Meter = ({ pct, tone = 'ok' }: { pct: number; tone?: string }) => <div className="meter-track"><div className={`meter-fill ${tone}`} style={{ width: `${Math.min(100, pct)}%` }} /></div>;
const Kpi = ({ label, val, sub, color }: { label: string; val: string; sub: string; color?: string }) => (
  <div className="card card-pad kpi-card"><div className="field-label">{label}</div><div className="num" style={{ fontSize: 24, fontWeight: 800, color }}>{val}</div><div style={MUTED}>{sub}</div></div>
);
const TableCard = ({ span, title, right, cols, children, top }: { span: string; title: ReactNode; right?: ReactNode; cols: string[]; children: ReactNode; top?: ReactNode }) => (
  <div className={`card ${span}`}><div className="card-head"><h3 className="card-title">{title}</h3>{right}</div>{top}<div className="table-wrap"><table className="data-table"><thead><tr>{cols.map((c) => <th key={c}>{c}</th>)}</tr></thead><tbody>{children}</tbody></table></div></div>
);

interface NgoData {
  donations: ngo.NgoDonation[]; grants: ngo.NgoGrant[]; members: ngo.NgoMember[]; stipends: ngo.NgoStipend[];
  courses: ngo.NgoCourse[]; zppPackets: ngo.NgoZppPacket[]; checkins: ngo.NgoPartnerCheckin[];
  channels: ngo.NgoSocialChannel[]; drops: ngo.NgoPromoDrop[]; groups: ngo.NgoTargetGroup[];
  banners: ngo.BannerAuditRow[]; fanout: ngo.PromoFanoutResult | null;
  chapters: ngo.NgoChapter[]; outreach: ngo.NgoOutreachOrg[]; dedupe: ngo.DedupeCheckResult | null;
  adGrants: ngo.NgoAdGrant[]; media: ngo.NgoMediaApproval[];
  quotes: ngo.NgoVerifiedQuote[]; quoteCheck: ngo.VerifyQuoteResult | null;
  aeo: ngo.NgoAeoArticle[]; watch: ngo.NgoWatchItem[]; legal: ngo.NgoLegalReview[];
  devices: ngo.NgoFieldDevice[]; report: ngo.NgoBoardReport | null;
}

const INIT_DATA: NgoData = {
  donations: [], grants: [], members: [], stipends: [], courses: [], zppPackets: [], checkins: [],
  channels: [], drops: [], groups: [], banners: [], fanout: null,
  chapters: [], outreach: [], dedupe: null, adGrants: [], media: [],
  quotes: [], quoteCheck: null, aeo: [], watch: [], legal: [], devices: [], report: null,
};

const INIT_FORM = {
  donName: '', donSphere: 'ideell' as ngo.NgoSphere, donEur: '250.00', donPurpose: '',
  spendGrantId: 0, spendSphere: 'ideell' as ngo.NgoSphere, spendEur: '150.00', spendDesc: '',
  stipName: '', stipKind: 'ehrenamt_26a' as ngo.StipendKind, stipEur: '200.00',
  zppCourseId: 0, zppName: '', zppDob: '1988-05-14', zppAddr: 'Torstr. 42, 10119 Berlin',
  zppInsurer: 'TK Techniker Krankenkasse', zppRef: 'INV-2026-001', zppFeeEur: '195.00', zppAtt: '8', zppTot: '10',
  uscNet: 'urban_sports_club', uscExtId: '', uscMember: '',
  dropTitle: '', dropDate: '2026-12-20', dropVisual: '', dropRegUrl: '', dropDe: '', dropEn: '', shareDropId: 0,
  dedupeQuery: '', orgName: '', orgCat: 'school', orgCity: 'Berlin', orgContact: '', orgOptIn: true,
  medChan: 'meta_ads', medTitle: '', medPayload: '', medCostEur: '120.00', medCapEur: '500.00',
  quoteCand: '', reportPeriod: '2026-Q4',
};
type FormState = typeof INIT_FORM;

const TAB_MODULE: Record<NgoTab, string> = {
  funds: 'ngo-funds-grants',
  courses: 'ngo-courses-zpp',
  social: 'ngo-social-syndicator',
  outreach: 'ngo-outreach-chapters',
  ads: 'ngo-ads-studio',
  watch: 'ngo-watch-knowledge',
};

export function NgoView({
  enabledModules,
  fiscalMode,
  onNotify,
}: {
  enabledModules?: string[];
  fiscalMode?: string;
  onNotify: (msg: string, isError?: boolean) => void;
}) {
  const isTabEnabled = useCallback(
    (t: NgoTab) => !enabledModules || enabledModules.includes(TAB_MODULE[t]),
    [enabledModules]
  );
  const [tab, setTab] = useState<NgoTab>(() =>
    (['funds', 'courses', 'social', 'outreach', 'ads', 'watch'] as NgoTab[]).find((t) => isTabEnabled(t)) ?? 'funds'
  );
  useEffect(() => {
    if (!isTabEnabled(tab)) {
      const next = (['funds', 'courses', 'social', 'outreach', 'ads', 'watch'] as NgoTab[]).find((t) => isTabEnabled(t));
      if (next) setTab(next);
    }
  }, [tab, isTabEnabled]);
  const [overview, setOverview] = useState<ngo.NgoOverview | null>(null);
  const [err, setErr] = useState('');
  const [tabBusy, setTabBusy] = useState(false);
  const [d, setD] = useState<NgoData>(INIT_DATA);
  const [f, setForm] = useState<FormState>(INIT_FORM);
  const setF = <K extends keyof FormState>(k: K, v: FormState[K]) => setForm((p) => ({ ...p, [k]: v }));

  const loadOverview = useCallback(async () => {
    try { setOverview(await ngo.fetchNgoOverview()); setErr(''); }
    catch (e) { setErr(e instanceof Error ? e.message : String(e)); }
  }, []);

  const loadTab = useCallback(async (active: NgoTab) => {
    setTabBusy(true);
    try {
      if (active === 'funds') {
        const [don, gr, mb, st] = await Promise.allSettled([ngo.listDonations(), ngo.listGrants(), ngo.listMembers(), ngo.listStipends()]);
        const gl = settled(gr, []);
        setD((p) => ({ ...p, donations: settled(don, []), grants: gl, members: settled(mb, []), stipends: settled(st, []) }));
        if (gl.length > 0) setForm((p) => (p.spendGrantId ? p : { ...p, spendGrantId: gl[0].id }));
      } else if (active === 'courses') {
        const [co, zp, ci] = await Promise.allSettled([ngo.listCourses(), ngo.listZppPackets(), ngo.listPartnerCheckins()]);
        const cl = settled(co, []);
        setD((p) => ({ ...p, courses: cl, zppPackets: settled(zp, []), checkins: settled(ci, []) }));
        if (cl.length > 0) setForm((p) => (p.zppCourseId ? p : { ...p, zppCourseId: cl[0].id }));
      } else if (active === 'social') {
        const [ch, dr, gr, ba] = await Promise.allSettled([ngo.listSocialChannels(), ngo.listSocialDrops(), ngo.listSocialGroups(), ngo.auditSocialBanners(ngo.todayYmdInt())]);
        const dl = settled(dr, []);
        setD((p) => ({ ...p, channels: settled(ch, []), drops: dl, groups: settled(gr, []), banners: settled(ba, []) }));
        if (dl.length > 0) setForm((p) => (p.shareDropId ? p : { ...p, shareDropId: dl[0].id }));
      } else if (active === 'outreach') {
        const [cp, ou] = await Promise.allSettled([ngo.listChapters(), ngo.listOutreach()]);
        setD((p) => ({ ...p, chapters: settled(cp, []), outreach: settled(ou, []) }));
      } else if (active === 'ads') {
        const [ag, mq] = await Promise.allSettled([ngo.listAdGrants(), ngo.listMediaApprovals()]);
        setD((p) => ({ ...p, adGrants: settled(ag, []), media: settled(mq, []) }));
      } else {
        const [qt, ae, wi, lr, fd] = await Promise.allSettled([ngo.listQuotes(), ngo.listAeoArticles(), ngo.listWatchItems(), ngo.listLegalReviews(), ngo.listFieldDevices()]);
        setD((p) => ({ ...p, quotes: settled(qt, []), aeo: settled(ae, []), watch: settled(wi, []), legal: settled(lr, []), devices: settled(fd, []) }));
      }
    } finally { setTabBusy(false); }
  }, []);

  useEffect(() => { void loadOverview(); }, [loadOverview]);
  useEffect(() => { void loadTab(tab); }, [tab, loadTab]);
  useEffect(() => {
    const onTopic = (ev: Event) => {
      const t = (ev as CustomEvent<string>).detail;
      if (t === 'ngo' || t === 'reconnect') { void loadOverview(); void loadTab(tab); }
    };
    window.addEventListener('statera:live-topic', onTopic);
    return () => window.removeEventListener('statera:live-topic', onTopic);
  }, [loadOverview, loadTab, tab]);

  const runAction = async (fn: () => Promise<string>) => {
    try { onNotify(await fn()); await Promise.all([loadOverview(), loadTab(tab)]); }
    catch (e) { onNotify(e instanceof Error ? e.message : String(e), true); }
  };
  const onSub = (fn: () => Promise<string>) => (e: FormEvent) => { e.preventDefault(); void runAction(fn); };

  if (err) return <div className="card card-pad" style={{ borderColor: 'var(--danger)', color: 'var(--danger)' }}><strong>NGO OS error:</strong> {err}</div>;
  if (!overview) return (
    <div className="kpi-grid"><div className="skeleton col-3" style={{ height: 96 }} /><div className="skeleton col-3" style={{ height: 96 }} /><div className="skeleton col-3" style={{ height: 96 }} /><div className="skeleton col-3" style={{ height: 96 }} /><div className="skeleton col-12" style={{ height: 380 }} /></div>
  );
  const attN = Math.max(0, Number.parseInt(f.zppAtt, 10) || 0);
  const totN = Math.max(0, Number.parseInt(f.zppTot, 10) || 0);
  const zppOk = totN > 0 && attN <= totN && attN * 5 >= totN * 4;
  const staleBanners = d.banners.filter((b) => b.freshness === 'stale_needs_swap');
  const ALL_TABS: Array<[NgoTab, ReactNode, string]> = [
    ['funds', <Coins size={14} key="f" />, 'Funds, Grants & Stipends'], ['courses', <GraduationCap size={14} key="c" />, 'Courses, ZPP & USC'],
    ['social', <Megaphone size={14} key="s" />, 'Event Broadcast & Banners'], ['outreach', <Building2 size={14} key="o" />, 'Chapters & Outreach CRM'],
    ['ads', <Lock size={14} key="a" />, 'Ad Grants & Media Gate'], ['watch', <ShieldCheck size={14} key="w" />, 'Quotes, AEO, Watch & Board'],
  ];
  const TABS = ALL_TABS.filter(([id]) => isTabEnabled(id));

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      <div className="kpi-grid" style={{ gridTemplateColumns: 'repeat(auto-fit, minmax(205px, 1fr))' }}>
        <Kpi label="SKR42 Donations Total" val={fmtEur(overview.donations_total_cents)} sub={`${overview.donations_count} § 10b receipts · ${overview.active_members} members`} />
        <Kpi label="Active Grants Utilized" val={fmtEur(overview.grants_spent_cents)} sub={`of ${fmtEur(overview.grants_budget_cents)} (${pctOf(overview.grants_spent_cents, overview.grants_budget_cents)}%)`} />
        <Kpi label="ZPP Packets & Courses" val={`${overview.zpp_packets_issued} packets`} sub={`${overview.courses_count} courses · ${overview.partner_checkins_count} USC check-ins`} />
        <Kpi label="Social Banners & Channels" val={`${overview.stale_banners_count} stale`} sub={`${overview.social_channels_count} channels · ${overview.target_groups_count} groups`} color={overview.stale_banners_count > 0 ? 'var(--danger)' : 'var(--ok)'} />
        <Kpi label="Media Gate & Watch Holds" val={`${overview.pending_media_approvals} pending`} sub={`${overview.aeo_held_count} held AEO · ${overview.watch_items_count} watch · ${overview.field_devices_outage} outages`} />
      </div>

      <div className="tabs" style={{ marginBottom: 0, flexWrap: 'wrap' }}>
        {TABS.map(([id, icon, label]) => (
          <button key={id} type="button" className={`tab-btn ${tab === id ? 'active' : ''}`} onClick={() => setTab(id)}>{icon} {label}</button>
        ))}
      </div>

      <NgoQuickCreateBar
        tab={tab}
        isEmpty={overview.donations_count === 0 && overview.courses_count === 0 && overview.chapters_count === 0}
        isDeProd={fiscalMode === 'de_prod'}
        onRun={(fn) => void runAction(fn)}
      />

      {tabBusy && <div className="kpi-grid"><div className="skeleton col-5" style={{ height: 220 }} /><div className="skeleton col-7" style={{ height: 220 }} /></div>}

      {!tabBusy && tab === 'funds' && (
        <div className="kpi-grid">
          <form className="card card-pad col-5" style={COL} onSubmit={onSub(async () => {
            const r = await ngo.createDonation({ donor_name: f.donName.trim(), sphere: f.donSphere, amount_cents: parseEurToMinor(f.donEur), purpose: f.donPurpose.trim() });
            setForm((p) => ({ ...p, donName: '', donPurpose: '' }));
            return `Recorded ${fmtEur(r.item.amount_cents)} (${r.item.receipt_kind})`;
          })}>
            <h3 className="card-title">Record SKR42 Donation (§ 10b EStG)</h3>
            <input className="input" required aria-label="Donor full name" placeholder="Donor full name" value={f.donName} onChange={(e) => setF('donName', e.target.value)} />
            <div style={grd('1fr 112px')}>
              <select className="select" value={f.donSphere} onChange={(e) => setF('donSphere', e.target.value as ngo.NgoSphere)}>{SPHERES.map(([v, l]) => <option key={v} value={v}>{l}</option>)}</select>
              <input className="input num" required value={f.donEur} onChange={(e) => setF('donEur', e.target.value)} aria-label="EUR" placeholder="EUR" />
            </div>
            <input className="input" aria-label="Purpose / Verwendungszweck" placeholder="Purpose / Verwendungszweck" value={f.donPurpose} onChange={(e) => setF('donPurpose', e.target.value)} />
            <div style={ROW}>
              <B c="badge-info" v={f.donSphere === 'wirtschaftlich' ? 'Commercial: non-deductible' : parseEurToMinor(f.donEur) <= 30000 ? '≤ €300 Simplified Proof' : '> €300 Formal § 10b'} />
              <button type="submit" className="btn btn-primary btn-sm">Record Donation</button>
            </div>
          </form>

          <div className="card col-7">
            <div className="card-head"><h3 className="card-title">Restricted Grants &amp; Sphere Spend ({d.grants.length})</h3><B c="badge-brand" v="§ 55 AO" /></div>
            <div className="card-pad" style={COL}>
              {d.grants.map((g) => {
                const p = pctOf(g.spent_cents, g.budget_cents);
                return (
                  <div key={g.id} style={{ padding: 10, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)' }}>
                    <div style={{ ...ROW, marginBottom: 4 }}><strong>{g.title} · {g.funder}</strong><B c="badge-info" v={`${g.sphere}${g.restricted ? ' · restricted' : ''}`} /></div>
                    <Meter pct={p} tone={p > 90 ? 'warn' : 'ok'} />
                    <div className="num" style={{ ...MUTED, marginTop: 4 }}>{fmtEur(g.spent_cents)} / {fmtEur(g.budget_cents)} ({p}%)</div>
                  </div>
                );
              })}
              {d.grants.length > 0 && (
                <form style={{ ...grd('1.2fr 1fr 86px 1fr auto'), paddingTop: 8, borderTop: '1px solid var(--border)' }} onSubmit={onSub(async () => {
                  await ngo.spendGrant(f.spendGrantId, { spend_sphere: f.spendSphere, amount_cents: parseEurToMinor(f.spendEur), description: f.spendDesc.trim() });
                  setF('spendDesc', ''); return `Grant #${f.spendGrantId} sphere spend booked`;
                })}>
                  <select className="select" value={f.spendGrantId} onChange={(e) => setF('spendGrantId', Number(e.target.value))}>{d.grants.map((g) => <option key={g.id} value={g.id}>{g.title}</option>)}</select>
                  <select className="select" value={f.spendSphere} onChange={(e) => setF('spendSphere', e.target.value as ngo.NgoSphere)}>{SPHERES.map(([v]) => <option key={v} value={v}>{v}</option>)}</select>
                  <input className="input num" value={f.spendEur} onChange={(e) => setF('spendEur', e.target.value)} />
                  <input className="input" aria-label="Note" placeholder="Note" value={f.spendDesc} onChange={(e) => setF('spendDesc', e.target.value)} />
                  <button type="submit" className="btn btn-primary btn-sm">Spend</button>
                </form>
              )}
            </div>
          </div>

          <TableCard span="col-7" title={`Recent SKR42 Donations (${d.donations.length}) · Members (${d.members.length})`} cols={['Donor', 'Sphere', 'Amount', 'Receipt']}>
            {d.donations.slice(0, 8).map((x) => <tr key={x.id}><td><strong>{x.donor_name}</strong></td><td><B c="badge-neutral" v={x.sphere} /></td><td className="num">{fmtEur(x.amount_cents)}</td><td><B v={x.receipt_kind} /></td></tr>)}
          </TableCard>

          <div className="card card-pad col-5" style={COL}>
            <h3 className="card-title">Ehrenamt / Übungsleiter Stipend Caps (§ 3 Nr. 26/26a)</h3>
            <form style={grd('1fr 1fr 84px auto')} onSubmit={onSub(async () => {
              const r = await ngo.createStipend({ volunteer_name: f.stipName.trim(), kind: f.stipKind, tax_year: new Date().getFullYear(), amount_cents: parseEurToMinor(f.stipEur) });
              setF('stipName', ''); return `Stipend logged (YTD ${fmtEur(r.item.ytd_after_cents)})`;
            })}>
              <input className="input" required aria-label="Volunteer" placeholder="Volunteer" value={f.stipName} onChange={(e) => setF('stipName', e.target.value)} />
              <select className="select" value={f.stipKind} onChange={(e) => setF('stipKind', e.target.value as ngo.StipendKind)}><option value="ehrenamt_26a">Ehrenamt (€840)</option><option value="uebungsleiter_26">Übungsleiter (€3k)</option></select>
              <input className="input num" value={f.stipEur} onChange={(e) => setF('stipEur', e.target.value)} />
              <button type="submit" className="btn btn-primary btn-sm">Log</button>
            </form>
            {d.stipends.slice(0, 5).map((s) => (
              <div key={s.id} style={{ fontSize: 12.5 }}>
                <div style={ROW}><strong>{s.volunteer_name}</strong><span className="num">{fmtEur(s.ytd_after_cents)} / {fmtEur(s.annual_cap_cents)}</span></div>
                <div style={{ marginTop: 4 }}><Meter pct={pctOf(s.ytd_after_cents, s.annual_cap_cents)} tone={pctOf(s.ytd_after_cents, s.annual_cap_cents) >= 90 ? 'warn' : 'info'} /></div>
              </div>
            ))}
          </div>
        </div>
      )}

      {!tabBusy && tab === 'courses' && (
        <div className="kpi-grid">
          <TableCard span="col-7" title={`Course Ladder (${d.courses.length})`} right={<B c="badge-ok" v="ZPP § 20 SGB V" />} cols={['Course', 'ZPP ID', 'Teachers', 'Units', 'Fee']}>
            {d.courses.map((c) => (
              <tr key={c.id}>
                <td><strong>{c.title}</strong><div style={MUTED}>{c.track_level || 'Core'}</div></td>
                <td><B c={c.zpp_certified ? 'badge-ok' : 'badge-neutral'} v={c.zpp_certified ? (c.zpp_course_id || 'Certified') : 'Non-ZPP'} /></td>
                <td style={{ fontSize: 12 }}>{c.primary_teacher || '—'}{c.fallback_teacher ? ` / ${c.fallback_teacher}` : ''}</td>
                <td className="num">{c.total_units}</td><td className="num">{fmtEur(c.fee_cents)}</td>
              </tr>
            ))}
          </TableCard>

          <form className="card card-pad col-5" style={COL} onSubmit={onSub(async () => {
            const r = await ngo.issueZppPacket({ course_id: f.zppCourseId, participant_name: f.zppName.trim(), participant_dob: f.zppDob.trim(), participant_address: f.zppAddr.trim(), insurer_name: f.zppInsurer.trim(), paid_fee_cents: parseEurToMinor(f.zppFeeEur), paid_receipt_ref: f.zppRef.trim(), attended_units: attN, total_units: totN });
            setF('zppName', ''); return `Issued ZPP Packet ${r.item.packet_number}`;
          })}>
            <div style={ROW}><h3 className="card-title">Fail-Closed ZPP Packet Issuer</h3><B c={zppOk ? 'badge-ok' : 'badge-danger'} v={`${totN > 0 ? pctOf(attN, totN) : 0}% ${zppOk ? '≥80% Eligible' : '<80% Blocked'}`} /></div>
            <select className="select" value={f.zppCourseId} onChange={(e) => setF('zppCourseId', Number(e.target.value))}>{d.courses.map((c) => <option key={c.id} value={c.id}>{c.title}</option>)}</select>
            <div style={grd('1fr 118px')}>
              <input className="input" required aria-label="Participant name" placeholder="Participant name" value={f.zppName} onChange={(e) => setF('zppName', e.target.value)} />
              <input className="input mono" required value={f.zppDob} onChange={(e) => setF('zppDob', e.target.value)} />
            </div>
            <input className="input" required aria-label="Address" placeholder="Address" value={f.zppAddr} onChange={(e) => setF('zppAddr', e.target.value)} />
            <div style={grd('1fr 1fr')}>
              <input className="input" required aria-label="Krankenkasse" placeholder="Krankenkasse" value={f.zppInsurer} onChange={(e) => setF('zppInsurer', e.target.value)} />
              <input className="input mono" required aria-label="Receipt ref" placeholder="Receipt ref" value={f.zppRef} onChange={(e) => setF('zppRef', e.target.value)} />
            </div>
            <div style={grd('1fr 76px 76px')}>
              <input className="input num" required value={f.zppFeeEur} onChange={(e) => setF('zppFeeEur', e.target.value)} />
              <input className="input num" type="number" min={0} value={f.zppAtt} onChange={(e) => setF('zppAtt', e.target.value)} title="Attended units" />
              <input className="input num" type="number" min={1} value={f.zppTot} onChange={(e) => setF('zppTot', e.target.value)} title="Total units" />
            </div>
            <button type="submit" className="btn btn-primary btn-sm">Issue § 20 SGB V Packet</button>
          </form>

          <TableCard span="col-7" title={`Issued ZPP Packets (${d.zppPackets.length})`} cols={['Packet', 'Participant', 'Insurer', 'Attendance', 'Paid']}>
            {d.zppPackets.slice(0, 6).map((z) => <tr key={z.id}><td className="mono">{z.packet_number}</td><td>{z.participant_name}</td><td>{z.insurer_name}</td><td className="num">{z.attended_units}/{z.total_units}</td><td className="num">{fmtEur(z.paid_fee_cents)}</td></tr>)}
          </TableCard>

          <div className="card card-pad col-5" style={COL}>
            <h3 className="card-title">Urban Sports Club / Wellpass Check-In ({d.checkins.length})</h3>
            <form style={grd('1fr 1fr')} onSubmit={onSub(async () => {
              await ngo.recordPartnerCheckin({ course_id: f.zppCourseId, partner_network: f.uscNet, member_external_id: f.uscExtId.trim() || `USC-${Date.now()}`, member_name: f.uscMember.trim() });
              setForm((p) => ({ ...p, uscMember: '', uscExtId: '' })); return 'Partner check-in recorded';
            })}>
              <select className="select" value={f.uscNet} onChange={(e) => setF('uscNet', e.target.value)}><option value="urban_sports_club">Urban Sports Club</option><option value="wellpass">EGYM Wellpass</option></select>
              <input className="input mono" aria-label="Member ID" placeholder="Member ID" value={f.uscExtId} onChange={(e) => setF('uscExtId', e.target.value)} />
              <input className="input" required aria-label="Member name" placeholder="Member name" value={f.uscMember} onChange={(e) => setF('uscMember', e.target.value)} />
              <button type="submit" className="btn btn-primary btn-sm">Record Check-In</button>
            </form>
            {d.checkins.slice(0, 4).map((ci) => <div key={ci.id} style={{ ...ROW, fontSize: 12, padding: '6px 8px', borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)' }}><span><strong>{ci.member_name || ci.member_external_id}</strong> · {ci.partner_network}</span><B c="badge-ok" v={ci.status} /></div>)}
          </div>
        </div>
      )}

      {!tabBusy && tab === 'social' && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
          <div className="card card-pad" style={{ ...COL, borderColor: staleBanners.length > 0 ? 'var(--danger)' : 'var(--ok)' }}>
            <div style={{ ...ROW, flexWrap: 'wrap' }}>
              <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>{staleBanners.length > 0 ? <AlertTriangle size={16} style={{ color: 'var(--danger)' }} /> : <CheckCircle2 size={16} style={{ color: 'var(--ok)' }} />}<strong>Stale Cover Banner Watchdog ({staleBanners.length} expired needing swap)</strong></div>
              <button type="button" className="btn btn-sm" onClick={() => void runAction(async () => { const items = await ngo.auditSocialBanners(ngo.todayYmdInt()); setD((p) => ({ ...p, banners: items })); return `Banner audit refreshed (${items.filter((b) => b.freshness === 'stale_needs_swap').length} stale)`; })}><RefreshCw size={12} /> Refresh Audit</button>
            </div>
            {staleBanners.length > 0 && <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>{staleBanners.map((b) => <B key={b.channel_id} c="badge-danger" v={`${b.platform} ${b.handle} (${b.owner_name}) · ended ${b.banner_event_end_day}`} />)}</div>}
          </div>
          <div className="kpi-grid">
            <form className="card card-pad col-5" style={COL} onSubmit={onSub(async () => {
              const r = await ngo.createSocialDrop({ event_title: f.dropTitle.trim(), event_date: f.dropDate, visual_url: f.dropVisual.trim(), registration_url: f.dropRegUrl.trim(), copy_de: f.dropDe.trim(), copy_en: f.dropEn.trim() });
              setForm((p) => ({ ...p, dropTitle: '', dropDe: '', dropEn: '', shareDropId: r.item.id }));
              const fo = await ngo.fanoutSocialDrop(r.item.id); setD((p) => ({ ...p, fanout: fo }));
              return `Broadcasted "${r.item.event_title}" across ${fo.dispatches.length} channel(s)`;
            })}>
              <div style={ROW}><h3 className="card-title">One-Upload Event Promo Drop</h3><B c={f.dropDe.trim() && f.dropEn.trim() ? 'badge-ok' : 'badge-warn'} v={f.dropDe.trim() && f.dropEn.trim() ? 'DE/EN Ready' : 'Needs DE + EN'} /></div>
              <div style={grd('1fr 122px')}><input className="input" required aria-label="Event title" placeholder="Event title" value={f.dropTitle} onChange={(e) => setF('dropTitle', e.target.value)} /><input className="input mono" required value={f.dropDate} onChange={(e) => setF('dropDate', e.target.value)} /></div>
              <input className="input" required aria-label="Visual URL (https://...)" placeholder="Visual URL (https://...)" value={f.dropVisual} onChange={(e) => setF('dropVisual', e.target.value)} />
              <input className="input" required aria-label="Registration URL (https://...)" placeholder="Registration URL (https://...)" value={f.dropRegUrl} onChange={(e) => setF('dropRegUrl', e.target.value)} />
              <textarea className="textarea" style={{ minHeight: 48 }} aria-label="German Copy (DE)" placeholder="German Copy (DE)..." value={f.dropDe} onChange={(e) => setF('dropDe', e.target.value)} />
              <textarea className="textarea" style={{ minHeight: 48 }} aria-label="English Copy (EN)" placeholder="English Copy (EN)..." value={f.dropEn} onChange={(e) => setF('dropEn', e.target.value)} />
              <button type="submit" className="btn btn-primary btn-sm"><Send size={13} /> Upload, Broadcast &amp; Ping Owners</button>
            </form>
            <div className="card col-7">
              <div className="card-head"><h3 className="card-title">Social Channels &amp; Owners ({d.channels.length})</h3><B c="badge-info" v="Auto-API vs Owner Ping" /></div>
              <div className="table-wrap"><table className="data-table"><thead><tr><th>Platform / Handle</th><th>Owner</th><th>Mode</th><th>Bilingual</th></tr></thead><tbody>{d.channels.map((ch) => <tr key={ch.id}><td><strong>{ch.platform}</strong> <span className="mono">{ch.handle}</span></td><td>{ch.owner_name || '—'}</td><td><B c={ch.api_supported && ch.auto_approved ? 'badge-ok' : 'badge-warn'} v={ch.api_supported ? 'Auto-API' : 'Manual Ping'} /></td><td><B c={ch.require_bilingual_de_en ? 'badge-brand' : 'badge-neutral'} v={ch.require_bilingual_de_en ? 'DE/EN' : 'Single'} /></td></tr>)}</tbody></table></div>
              {d.drops.length > 0 && <div className="card-pad" style={{ ...COL, borderTop: '1px solid var(--border)' }}>{d.drops.slice(0, 4).map((dr) => <div key={dr.id} style={ROW}><span style={{ fontSize: 13 }}><strong>{dr.event_title}</strong> ({dr.event_date})</span><button type="button" className="btn btn-sm btn-primary" onClick={() => void runAction(async () => { const fo = await ngo.fanoutSocialDrop(dr.id); setD((p) => ({ ...p, fanout: fo })); return `Fan-out dispatched (${fo.dispatches.length} channels)`; })}><Megaphone size={12} /> Broadcast &amp; Ping Owners</button></div>)}</div>}
            </div>
          </div>
          {d.fanout && (
            <div className="card card-pad" style={{ borderColor: 'var(--brand)' }}>
              <div style={{ fontWeight: 700, marginBottom: 8 }}>Per-Channel Dispatch Outcomes (Drop #{d.fanout.drop_id})</div>
              <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(250px, 1fr))', gap: 8 }}>{d.fanout.dispatches.map((x, i) => <div key={`${x.channel_id}-${i}`} style={{ padding: 10, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', fontSize: 12 }}><div style={{ ...ROW, marginBottom: 4 }}><strong>{x.platform} {x.handle}</strong><B v={x.outcome} /></div><div style={MUTED}>Owner: {x.owner_name} · {x.action_message}</div></div>)}</div>
            </div>
          )}
          <TableCard span="col-12" title={`Curated Community Groups & Anti-Spam Relay (${d.groups.length})`} right={d.drops.length > 0 ? <select className="select" style={{ width: 'auto', minWidth: 180 }} value={f.shareDropId} onChange={(e) => setF('shareDropId', Number(e.target.value))}>{d.drops.map((dr) => <option key={dr.id} value={dr.id}>Drop: {dr.event_title}</option>)}</select> : undefined} cols={['Group', 'City', 'Cooldown', 'Permission', 'Action']}>
            {d.groups.map((g) => <tr key={g.id}><td><strong>{g.name}</strong> <B c="badge-neutral" v={g.platform} /></td><td>{g.city || 'Berlin'}</td><td className="num">{g.min_cooldown_days}d</td><td><B c={g.posting_permitted && g.active ? 'badge-ok' : 'badge-danger'} v={g.posting_permitted ? 'Permitted' : 'Blocked'} /></td><td><button type="button" className="btn btn-sm" disabled={!f.shareDropId} onClick={() => void runAction(async () => { await ngo.shareSocialGroup({ drop_id: f.shareDropId, group_id: g.id }); return `Shared drop #${f.shareDropId} to ${g.name}`; })}><Share2 size={12} /> Share to Group</button></td></tr>)}
          </TableCard>
        </div>
      )}

      {!tabBusy && tab === 'outreach' && (
        <div className="kpi-grid">
          <TableCard span="col-6" title={`City & Campus Chapters (${d.chapters.length})`} cols={['Chapter', 'City', 'Coordinator', 'Volunteers']}>
            {d.chapters.map((c) => <tr key={c.id}><td><strong>{c.name}</strong></td><td>{c.city}</td><td>{c.lead_name || '—'}</td><td className="num">{c.active_volunteers}</td></tr>)}
          </TableCard>

          <div className="card card-pad col-6" style={COL}>
            <h3 className="card-title">Umlaut-Aware German Contact Dedupe Checker</h3>
            <form style={{ display: 'flex', gap: 8 }} onSubmit={(e) => { e.preventDefault(); if (f.dedupeQuery.trim()) void ngo.checkContactDedupe(f.dedupeQuery.trim()).then((r) => setD((p) => ({ ...p, dedupe: r }))).catch((ex) => onNotify(String(ex), true)); }}>
              <input className="input" aria-label="Try Förster vs Foerster or Weiß" placeholder="Try Förster vs Foerster or Weiß..." value={f.dedupeQuery} onChange={(e) => setF('dedupeQuery', e.target.value)} />
              <button type="submit" className="btn btn-primary btn-sm"><Search size={13} /> Check</button>
            </form>
            {d.dedupe && <div style={{ padding: 10, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', fontSize: 12.5 }}><div>Normalized key: <strong className="mono">{d.dedupe.normalized_key}</strong></div><div style={{ marginTop: 4 }}>{d.dedupe.existing_matches.length > 0 ? `Matches: ${d.dedupe.existing_matches.join(', ')}` : 'No duplicate contacts found.'}</div></div>}
          </div>

          <TableCard span="col-12" title={`Outreach Funnel: Schools, Hospitals, Prisons, Companies & Clubs (${d.outreach.length})`} cols={['Organization', 'Segment', 'City', 'Contact', 'Stage', 'DSGVO']} top={
            <form className="card-pad" style={{ ...grd('1.3fr 130px 110px 1fr auto auto'), borderBottom: '1px solid var(--border)', alignItems: 'center' }} onSubmit={onSub(async () => {
              await ngo.createOutreach({ name: f.orgName.trim(), category: f.orgCat, city: f.orgCity.trim(), contact_name: f.orgContact.trim(), dsgvo_opt_in: f.orgOptIn, stage: 'outreach' });
              setForm((p) => ({ ...p, orgName: '', orgContact: '' })); return 'Outreach organization saved';
            })}>
              <input className="input" required aria-label="Organization name" placeholder="Organization name" value={f.orgName} onChange={(e) => setF('orgName', e.target.value)} />
              <select className="select" value={f.orgCat} onChange={(e) => setF('orgCat', e.target.value)}><option value="school">School</option><option value="hospital">Hospital</option><option value="prison">Prison</option><option value="company">Company</option><option value="club">Club</option></select>
              <input className="input" aria-label="City" placeholder="City" value={f.orgCity} onChange={(e) => setF('orgCity', e.target.value)} />
              <input className="input" aria-label="Contact" placeholder="Contact" value={f.orgContact} onChange={(e) => setF('orgContact', e.target.value)} />
              <label style={{ display: 'flex', alignItems: 'center', gap: 5, fontSize: 12 }}><input type="checkbox" checked={f.orgOptIn} onChange={(e) => setF('orgOptIn', e.target.checked)} /> DSGVO</label>
              <button type="submit" className="btn btn-primary btn-sm">Add</button>
            </form>
          }>
            {d.outreach.map((o) => <tr key={o.id}><td><strong>{o.name}</strong></td><td><B c="badge-info" v={o.category} /></td><td>{o.city}</td><td>{o.contact_name || '—'}</td><td><B c="badge-neutral" v={o.stage} /></td><td><B c={o.dsgvo_opt_in ? 'badge-ok' : 'badge-danger'} v={o.dsgvo_opt_in ? 'Opted In' : 'No Consent'} /></td></tr>)}
          </TableCard>
        </div>
      )}

      {!tabBusy && tab === 'ads' && (
        <div className="kpi-grid">
          <TableCard span="col-12" title={`Google Ad Grants ($10k / $40k) Pacing & 14-Day Learning Guard (${d.adGrants.length})`} cols={['Campaign', 'Tier', 'Utilization', 'Pacing', '14d Learning Guard']}>
            {d.adGrants.map((a) => (
              <tr key={a.id}>
                <td><strong>{a.name}</strong></td><td><B c="badge-neutral" v={a.tier} /></td>
                <td style={{ minWidth: 180 }}><Meter pct={a.pacing.utilization_pct} tone="info" /><div className="num" style={MUTED}>{fmtEur(a.spent_cents)} / {fmtEur(a.monthly_budget_cents)} ({a.pacing.utilization_pct}%)</div></td>
                <td><B v={a.pacing.pacing_status} /></td>
                <td><B c={a.pacing.learning_guard_active ? 'badge-warn' : 'badge-ok'} v={a.pacing.learning_guard_active ? `Guard Active (d${a.campaign_age_days}/14)` : 'Post-Learning'} /></td>
              </tr>
            ))}
          </TableCard>

          <form className="card card-pad col-5" style={COL} onSubmit={onSub(async () => {
            await ngo.createMediaApproval({ channel: f.medChan, title: f.medTitle.trim(), payload_text: f.medPayload.trim(), quoted_cost_cents: parseEurToMinor(f.medCostEur), budget_cap_cents: parseEurToMinor(f.medCapEur) });
            setForm((p) => ({ ...p, medTitle: '', medPayload: '' })); return 'Submitted to SHA-256 approval queue';
          })}>
            <h3 className="card-title">Submit Media Draft (SHA-256 Lock)</h3>
            <div style={grd('122px 1fr')}>
              <select className="select" value={f.medChan} onChange={(e) => setF('medChan', e.target.value)}><option value="meta_ads">Meta Ads</option><option value="google_ads">Google Ads</option><option value="instagram">Instagram</option></select>
              <input className="input" required aria-label="Creative title" placeholder="Creative title" value={f.medTitle} onChange={(e) => setF('medTitle', e.target.value)} />
            </div>
            <textarea className="textarea" required style={{ minHeight: 54 }} aria-label="Exact payload copy (SHA-256 hashed)" placeholder="Exact payload copy (SHA-256 hashed)..." value={f.medPayload} onChange={(e) => setF('medPayload', e.target.value)} />
            <div style={grd('1fr 1fr')}>
              <input className="input num" value={f.medCostEur} onChange={(e) => setF('medCostEur', e.target.value)} aria-label="Quoted EUR" placeholder="Quoted EUR" />
              <input className="input num" value={f.medCapEur} onChange={(e) => setF('medCapEur', e.target.value)} aria-label="Cap EUR" placeholder="Cap EUR" />
            </div>
            <button type="submit" className="btn btn-primary btn-sm">Submit for Hash-Locked Approval</button>
          </form>

          <TableCard span="col-7" title={`SHA-256 Content-Hash Media Queue (${d.media.length})`} cols={['Draft', 'SHA-256 Hash', 'Cost / Cap', 'Status', 'Actions']}>
            {d.media.map((m) => (
              <tr key={m.id}>
                <td><strong>{m.title}</strong><div style={MUTED}>{m.channel}</div></td><td className="mono">{m.content_hash.slice(0, 12)}…</td>
                <td className="num">{fmtEur(m.quoted_cost_cents)} / {fmtEur(m.budget_cap_cents)}</td><td><B v={m.status} /></td>
                <td style={{ display: 'flex', gap: 6 }}>
                  {!m.human_approved && <button type="button" className="btn btn-sm" onClick={() => void runAction(async () => { await ngo.approveMedia(m.id, m.content_hash); return `Approved SHA-256 hash for #${m.id}`; })}>Approve</button>}
                  {m.status !== 'published' && <button type="button" className="btn btn-sm btn-ok" onClick={() => void runAction(async () => { await ngo.publishMedia(m.id, m.payload_text); return `Published #${m.id} (hash verified)`; })}>Publish</button>}
                </td>
              </tr>
            ))}
          </TableCard>
        </div>
      )}

      {!tabBusy && tab === 'watch' && (
        <div className="kpi-grid">
          <div className="card card-pad col-6" style={COL}>
            <div style={ROW}><h3 className="card-title">Live FTS5 Quote Verifier ({d.quotes.length} corpus)</h3><B c="badge-info" v="0 present, 1 requote, 2 remove" /></div>
            <form style={{ display: 'flex', gap: 8 }} onSubmit={(e) => { e.preventDefault(); if (f.quoteCand.trim()) void ngo.verifyQuote(f.quoteCand.trim()).then((r) => setD((p) => ({ ...p, quoteCheck: r }))).catch((ex) => onNotify(String(ex), true)); }}>
              <input className="input" aria-label="Paste candidate quote to verify verbatim" placeholder="Paste candidate quote to verify verbatim..." value={f.quoteCand} onChange={(e) => setF('quoteCand', e.target.value)} />
              <button type="submit" className="btn btn-primary btn-sm">Verify</button>
            </form>
            {d.quoteCheck && (
              <div style={{ ...ROW, padding: 10, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)' }}>
                <div><B v={d.quoteCheck.status} /> <span className="mono" style={MUTED}>exit={d.quoteCheck.exit_code}</span>{d.quoteCheck.matched_sources.length > 0 && <div style={{ ...MUTED, marginTop: 4 }}>{d.quoteCheck.matched_sources.join(' · ')}</div>}</div>
                <B c={d.quoteCheck.publish_allowed ? 'badge-ok' : 'badge-danger'} v={d.quoteCheck.publish_allowed ? 'May Publish' : 'Blocked'} />
              </div>
            )}
          </div>

          <TableCard span="col-6" title={`AEO Clinical & Helpline Queue (${d.aeo.length})`} cols={['Article', 'Clinical', 'Review / Helpline', 'Outcome']}>
            {d.aeo.map((a) => <tr key={a.id}><td><strong>{a.title}</strong></td><td><B c={a.touches_clinical ? 'badge-warn' : 'badge-neutral'} v={a.touches_clinical ? 'Clinical' : 'General'} /></td><td style={{ fontSize: 12 }}>{a.human_reviewed ? 'Reviewed' : 'Pending'} · {a.has_helpline_box ? 'Helpline OK' : 'Missing'}</td><td><B v={a.publish_outcome} /></td></tr>)}
          </TableCard>

          <TableCard span="col-6" title={`Press & Sentiment Watch (${d.watch.length})`} right={<B c="badge-info" v="≤1 brief/d · ≥6h urgent" />} cols={['Source / Headline', 'Sentiment', 'Budget Outcome']}>
            {d.watch.map((w) => <tr key={w.id}><td><strong>{w.title}</strong><div style={MUTED}>{w.source}</div></td><td><B c="badge-neutral" v={w.sentiment_side} /></td><td><B v={w.alert_outcome} /></td></tr>)}
          </TableCard>

          <div className="card col-6">
            <div className="card-head"><h3 className="card-title"><Scale size={14} style={{ marginRight: 5 }} />3-Lens Legal ({d.legal.length}) &amp; <Cpu size={14} style={{ margin: '0 4px' }} />Field Devices ({d.devices.length})</h3></div>
            <div className="card-pad" style={COL}>
              {d.legal.slice(0, 3).map((l) => <div key={l.id} style={{ ...ROW, fontSize: 12.5 }}><span><strong>{l.title}</strong> ({l.jurisdiction})</span><B v={l.compliance_status} /></div>)}
              <div style={{ borderTop: '1px solid var(--border)', paddingTop: 8, display: 'flex', gap: 6, flexWrap: 'wrap' }}>
                {d.devices.map((x) => <B key={x.id} c={ngo.ngoOutcomeBadge(x.health)} v={`${x.device_name} (${x.location}): ${x.health}`} />)}
              </div>
            </div>
          </div>

          <div className="card card-pad col-12" style={COL}>
            <div style={{ ...ROW, flexWrap: 'wrap' }}>
              <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}><FileText size={16} style={{ color: 'var(--brand)' }} /><h3 className="card-title">Lineage-Pinned Board &amp; Funder Report</h3><SlidersHorizontal size={13} style={{ color: 'var(--ink-muted)' }} /></div>
              <div style={{ display: 'flex', gap: 8 }}><input className="input" style={{ width: 120 }} value={f.reportPeriod} onChange={(e) => setF('reportPeriod', e.target.value)} /><button type="button" className="btn btn-primary btn-sm" onClick={() => void ngo.generateBoardReport(f.reportPeriod).then((r) => { setD((p) => ({ ...p, report: r })); onNotify(`Board report generated (${r.outcome})`); }).catch((ex) => onNotify(String(ex), true))}>Generate Lineage-Pinned Board Report</button></div>
            </div>
            {d.report && <div className="table-wrap"><table className="data-table"><thead><tr><th>Metric ({d.report.period_label} · {d.report.outcome})</th><th>Grounded Value</th><th>Lineage Table</th><th>Source Query</th></tr></thead><tbody>{d.report.metrics.map((m) => <tr key={m.key}><td><strong>{m.label}</strong></td><td className="num">{m.key.includes('cents') ? fmtEur(m.value) : m.value}</td><td className="mono">{m.source_table}</td><td className="mono" style={MUTED}>{m.source_query}</td></tr>)}</tbody></table></div>}
          </div>
        </div>
      )}
    </div>
  );
}
