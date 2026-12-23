import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import { Copy, Download } from 'lucide-react';
import type { DriveGuidePayload } from '../../types';
import { getJson } from '../../api';

interface Props {
  privacy: boolean;
  onNotify: (msg: string, isError?: boolean) => void;
}

function inline(text: string): ReactNode[] {
  return text.split(/(\*\*[^*]+\*\*|`[^`]+`)/g).map((part, i) => {
    if (part.startsWith('**') && part.endsWith('**')) return <strong key={i}>{part.slice(2, -2)}</strong>;
    if (part.startsWith('`') && part.endsWith('`')) return <code key={i}>{part.slice(1, -1)}</code>;
    return <span key={i}>{part}</span>;
  });
}

function MarkdownPreview({ source }: { source: string }) {
  const lines = source.replace(/\r\n/g, '\n').split('\n');
  const blocks: ReactNode[] = [];
  let list: string[] = [];
  let fence: string[] | null = null;
  const flushList = () => {
    if (!list.length) return;
    const items = list;
    blocks.push(<ul key={`ul-${blocks.length}`}>{items.map((item, i) => <li key={i}>{inline(item)}</li>)}</ul>);
    list = [];
  };
  lines.forEach((line, i) => {
    if (line.startsWith('```')) {
      flushList();
      if (fence) {
        const body = fence.join('\n');
        blocks.push(<pre key={`pre-${i}`}><code>{body}</code></pre>);
        fence = null;
      } else fence = [];
      return;
    }
    if (fence) {
      fence.push(line);
      return;
    }
    if (line.startsWith('- ') || line.startsWith('* ')) {
      list.push(line.slice(2));
      return;
    }
    flushList();
    if (line.startsWith('### ')) blocks.push(<h3 key={i}>{inline(line.slice(4))}</h3>);
    else if (line.startsWith('## ')) blocks.push(<h2 key={i}>{inline(line.slice(3))}</h2>);
    else if (line.startsWith('# ')) blocks.push(<h1 key={i}>{inline(line.slice(2))}</h1>);
    else if (line.startsWith('> ')) blocks.push(<blockquote key={i}>{inline(line.slice(2))}</blockquote>);
    else if (line.trim()) blocks.push(<p key={i}>{inline(line)}</p>);
  });
  flushList();
  return <div className="md-preview">{blocks}</div>;
}

export function DriveGuideTab({ privacy, onNotify }: Props) {
  const [markdown, setMarkdown] = useState<string | null>(null);
  const [err, setErr] = useState('');
  const reqIdRef = useRef(0);

  const load = useCallback(async (signal?: AbortSignal) => {
    const reqId = ++reqIdRef.current;
    setMarkdown(null);
    setErr('');
    try {
      const res = await getJson<DriveGuidePayload>(`/api/v3/workspace-studio/drive-guide?privacy=${privacy ? 1 : 0}`, { signal });
      if (signal?.aborted || reqId !== reqIdRef.current) return;
      setMarkdown(res.markdown ?? '');
    } catch (e) {
      if (signal?.aborted || reqId !== reqIdRef.current || (e instanceof DOMException && e.name === 'AbortError')) return;
      setErr(e instanceof Error ? e.message : String(e));
    }
  }, [privacy]);

  useEffect(() => {
    const ac = new AbortController();
    void load(ac.signal);
    return () => ac.abort();
  }, [load]);

  const copy = async () => {
    if (!markdown) return;
    try {
      await navigator.clipboard.writeText(markdown);
      onNotify('Drive guide copied');
    } catch (e) {
      onNotify(e instanceof Error ? e.message : String(e), true);
    }
  };

  const download = () => {
    if (!markdown) return;
    const blob = new Blob([markdown], { type: 'text/markdown;charset=utf-8' });
    const url = URL.createObjectURL(blob);
    const link = document.createElement('a');
    link.href = url;
    link.download = 'team-drive-guide.md';
    document.body.appendChild(link);
    link.click();
    link.remove();
    window.setTimeout(() => URL.revokeObjectURL(url), 10_000);
  };

  if (err) {
    return (
      <div role="alert" className="card card-pad" style={{ borderColor: 'var(--danger)', color: 'var(--danger)' }}>
        <strong>Drive guide unavailable.</strong> {err}
        <div style={{ marginTop: 10 }}><button type="button" className="btn" onClick={() => void load()}>Try again</button></div>
      </div>
    );
  }
  if (markdown === null) {
    return <div className="skeleton" style={{ height: 320 }} />;
  }
  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
      <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
        <button type="button" className="btn" onClick={() => void copy()}><Copy size={14} /> Copy Markdown</button>
        <button type="button" className="btn btn-primary" onClick={download}><Download size={14} /> Download .md</button>
      </div>
      <article className="card card-pad">
        {markdown.trim() ? <MarkdownPreview source={markdown} /> : <p style={{ margin: 0, color: 'var(--ink-secondary)' }}>The guide is empty.</p>}
      </article>
    </div>
  );
}
