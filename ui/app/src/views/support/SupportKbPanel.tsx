import { useState } from 'react';
import { BookOpen, Globe, Plus, RefreshCw, Search, SlidersHorizontal, Trash2, X } from 'lucide-react';
import type { KbEvidenceHit, SupportKbDoc, SupportUnanswered } from '../../types';
import { humanizeEnum, postJson } from '../../api';

interface Props {
  kbDocs: SupportKbDoc[];
  unanswered: SupportUnanswered[];
  onReload: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function SupportKbPanel({ kbDocs, unanswered, onReload, onNotify }: Props) {
  const [title, setTitle] = useState('');
  const [category, setCategory] = useState('FAQ');
  const [bodyText, setBodyText] = useState('');
  const [crawlUrl, setCrawlUrl] = useState('');
  const [searchQ, setSearchQ] = useState('');
  const [priorQ, setPriorQ] = useState('');
  const [hits, setHits] = useState<KbEvidenceHit[]>([]);
  const [busy, setBusy] = useState(false);
  const [promoting, setPromoting] = useState<SupportUnanswered | null>(null);
  const [promoAnswer, setPromoAnswer] = useState('');

  const syncLive = async () => {
    setBusy(true);
    try {
      const r = await postJson<{
        ok: boolean;
        sync: { docs_synced: number; menu_items_indexed: number; venues_indexed: number; tables_indexed: number; products_indexed: number };
      }>('/api/v3/support/kb/sync-live', {});
      onNotify(
        `Synced ${r.sync.docs_synced} live docs (${r.sync.menu_items_indexed} menu items, ${r.sync.venues_indexed} halls, ${r.sync.tables_indexed} tables, ${r.sync.products_indexed} products)`
      );
      await onReload();
    } catch (e) {
      onNotify(String(e), true);
    } finally {
      setBusy(false);
    }
  };

  const addFaq = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!title.trim() || !bodyText.trim()) return;
    setBusy(true);
    try {
      await postJson('/api/v3/support/kb/faq', {
        title: title.trim(),
        category: category.trim() || 'FAQ',
        body_text: bodyText.trim(),
      });
      setTitle('');
      setBodyText('');
      onNotify('FAQ indexed into Knowledge Base');
      await onReload();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setBusy(false);
    }
  };

  const runCrawl = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!crawlUrl.trim()) return;
    setBusy(true);
    try {
      const r = await postJson<{ ok: boolean; title: string; chars: number }>('/api/v3/support/kb/crawl', {
        url: crawlUrl.trim(),
        category: 'Website',
      });
      setCrawlUrl('');
      onNotify(`Crawled "${r.title}" (${r.chars} chars) via SSRF-safe egress`);
      await onReload();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setBusy(false);
    }
  };

  const testSearch = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!searchQ.trim()) return;
    try {
      const r = await postJson<{ ok: boolean; hits: KbEvidenceHit[] }>('/api/v3/support/kb/search', {
        query: searchQ.trim(),
        prior_turn: priorQ.trim() || undefined,
      });
      setHits(r.hits ?? []);
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const promoteQuestion = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!promoting || !promoAnswer.trim()) return;
    setBusy(true);
    try {
      await postJson(`/api/v3/support/unanswered/${promoting.id}/promote`, {
        title: promoting.question_text,
        answer_body: promoAnswer.trim(),
        category: 'FAQ',
      });
      setPromoting(null);
      setPromoAnswer('');
      onNotify('Promoted unanswered question to live FAQ!');
      await onReload();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setBusy(false);
    }
  };

  const openUnanswered = unanswered.filter((u) => u.status === 'open');

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      {/* Closed-Loop Unanswered Queue */}
      <div className="card card-pad">
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 8, marginBottom: 10 }}>
          <div>
            <strong style={{ fontSize: 15 }}>Closed-Loop Unanswered Questions ({openUnanswered.length})</strong>
            <div style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>
              Whenever the AI has no grounded KB source, it logs the exact visitor question here for 1-click FAQ promotion.
            </div>
          </div>
          <button type="button" className="btn btn-primary btn-sm" disabled={busy} onClick={() => void syncLive()}>
            <RefreshCw size={13} /> Sync Live Menu, Tables, Venues & Products
          </button>
        </div>

        {openUnanswered.length === 0 ? (
          <div style={{ fontSize: 13, color: 'var(--ink-muted)', padding: '8px 0' }}>
            Zero knowledge gaps right now: every visitor question matched verified Statera data.
          </div>
        ) : (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
            {openUnanswered.map((u) => (
              <div
                key={u.id}
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  gap: 10,
                  padding: '10px 12px',
                  borderRadius: 'var(--radius-sm)',
                  background: 'var(--surface-2)',
                  flexWrap: 'wrap',
                }}
              >
                <div style={{ flex: 1, minWidth: 220 }}>
                  <div style={{ fontWeight: 600, fontSize: 13.5 }}>{u.question_text}</div>
                  <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>Asked {u.hit_count}×</div>
                </div>
                <div style={{ display: 'flex', gap: 6 }}>
                  <button type="button"
                    className="btn btn-primary btn-sm"
                    onClick={() => {
                      setPromoting(u);
                      setPromoAnswer('');
                    }}
                  >
                    <SlidersHorizontal size={12} /> Promote to FAQ
                  </button>
                  <button
                    type="button"
                    className="btn btn-sm"
                    aria-label="Dismiss unanswered question"
                    onClick={async () => {
                      try {
                        await postJson(`/api/v3/support/unanswered/${u.id}/dismiss`, {});
                        await onReload();
                      } catch (err) {
                        onNotify(err instanceof Error ? err.message : String(err), true);
                      }
                    }}
                    title="Dismiss"
                  >
                    <X size={12} />
                  </button>
                </div>
              </div>
            ))}
          </div>
        )}

        {promoting && (
          <form onSubmit={promoteQuestion} style={{ marginTop: 12, padding: 12, borderRadius: 'var(--radius-sm)', border: '1px solid var(--brand)', display: 'flex', flexDirection: 'column', gap: 8 }}>
            <strong style={{ fontSize: 13 }}>Turn into FAQ: “{promoting.question_text}”</strong>
            <textarea
              className="input"
              rows={3}
              aria-label="Write the verified answer guests should receive" placeholder="Write the verified answer guests should receive..."
              value={promoAnswer}
              onChange={(e) => setPromoAnswer(e.target.value)}
            />
            <div style={{ display: 'flex', gap: 8 }}>
              <button type="submit" className="btn btn-primary btn-sm" disabled={busy || !promoAnswer.trim()}>
                Publish FAQ to Knowledge Base
              </button>
              <button type="button" className="btn btn-sm" onClick={() => setPromoting(null)}>Cancel</button>
            </div>
          </form>
        )}
      </div>

      {/* Add FAQ + Crawl URL + Knowledge Base Search Tester */}
      <div className="kpi-grid">
        <form onSubmit={addFaq} className="card card-pad col-6" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 6, fontWeight: 700, fontSize: 14 }}>
            <Plus size={15} /> Add FAQ / Policy Article
          </div>
          <div style={{ display: 'flex', gap: 8 }}>
            <input className="input" aria-label="Article title" placeholder="Article title..." value={title} onChange={(e) => setTitle(e.target.value)} />
            <input className="input" style={{ maxWidth: 140 }} aria-label="Category" placeholder="Category" value={category} onChange={(e) => setCategory(e.target.value)} />
          </div>
          <textarea className="input" rows={3} aria-label="Exact grounded answer (hours, prices, allergens, policies)" placeholder="Exact grounded answer (hours, prices, allergens, policies)..." value={bodyText} onChange={(e) => setBodyText(e.target.value)} />
          <button type="submit" className="btn btn-primary btn-sm" disabled={busy || !title.trim() || !bodyText.trim()}>
            Index Page into Knowledge Base
          </button>
        </form>

        <div className="card card-pad col-6" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          <form onSubmit={runCrawl} style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 6, fontWeight: 700, fontSize: 14 }}>
              <Globe size={15} /> Crawl Public Website Page (SSRF-Hardened)
            </div>
            <div style={{ display: 'flex', gap: 8 }}>
              <input className="input" aria-label="Website URL to crawl" placeholder="https://example.org/faq" value={crawlUrl} onChange={(e) => setCrawlUrl(e.target.value)} />
              <button type="submit" className="btn btn-sm" disabled={busy || !crawlUrl.trim()}>Crawl</button>
            </div>
          </form>

          <form onSubmit={testSearch} style={{ display: 'flex', flexDirection: 'column', gap: 8, borderTop: '1px solid var(--border)', paddingTop: 10 }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 6, fontWeight: 700, fontSize: 14 }}>
              <Search size={15} /> Test Knowledge Base Search &amp; Follow-Up Retrieval
            </div>
            <div style={{ display: 'flex', gap: 6 }}>
              <input className="input" aria-label="Visitor question" placeholder="Visitor question..." value={searchQ} onChange={(e) => setSearchQ(e.target.value)} />
              <input className="input" style={{ maxWidth: 180 }} aria-label="Prior turn (optional)" placeholder="Prior turn (optional)" value={priorQ} onChange={(e) => setPriorQ(e.target.value)} />
              <button type="submit" className="btn btn-primary btn-sm">Test</button>
            </div>
            {hits.length > 0 && (
              <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                {hits.map((h) => (
                  <div key={h.doc_id} style={{ padding: 8, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', fontSize: 12 }}>
                    <div style={{ display: 'flex', justifyContent: 'space-between', fontWeight: 600 }}>
                      <span>{h.title}</span>
                      <span className="badge badge-ok">{(h.score_bps / 100).toFixed(1)}% · {humanizeEnum(h.source_kind)}</span>
                    </div>
                    <div style={{ color: 'var(--ink-muted)', marginTop: 3 }}>{h.snippet.slice(0, 160)}…</div>
                  </div>
                ))}
              </div>
            )}
          </form>
        </div>
      </div>

      {/* Indexed Knowledge Base Table */}
      <div className="card card-pad">
        <div style={{ display: 'flex', alignItems: 'center', gap: 6, fontWeight: 700, fontSize: 14.5, marginBottom: 10 }}>
          <BookOpen size={15} /> Indexed Knowledge Base ({kbDocs.length})
        </div>
        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(290px, 1fr))', gap: 10 }}>
          {kbDocs.map((d) => (
            <div key={d.id} style={{ padding: 12, borderRadius: 'var(--radius-sm)', border: '1px solid var(--border)', display: 'flex', flexDirection: 'column', gap: 6 }}>
              <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                <span className="badge badge-info">{humanizeEnum(d.source_kind)}</span>
                <span className="badge badge-neutral">{d.category}</span>
                {d.has_embedding && <span className="badge badge-ok">Vector</span>}
                <button
                  type="button"
                  className="btn btn-icon"
                  aria-label={`Delete knowledge base article ${d.title}`}
                  style={{ marginInlineStart: 'auto' }}
                  title="Delete KB doc"
                  onClick={async () => {
                    try {
                      await postJson(`/api/v3/support/kb/${d.id}/delete`, {});
                      await onReload();
                    } catch (err) {
                      onNotify(err instanceof Error ? err.message : String(err), true);
                    }
                  }}
                >
                  <Trash2 size={12} />
                </button>
              </div>
              <strong style={{ fontSize: 13.5 }}>{d.title}</strong>
              <div style={{ fontSize: 12, color: 'var(--ink-muted)', whiteSpace: 'pre-wrap' }}>
                {d.body_text.slice(0, 210)}{d.body_text.length > 210 ? '…' : ''}
              </div>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
