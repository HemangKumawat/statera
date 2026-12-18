import { useEffect, useState } from 'react';
import { createPortal } from 'react-dom';
import { Check, Copy, Lock, Upload, X } from 'lucide-react';
import { postJson } from '../../api';

interface Props {
  onClose: () => void;
  onImported: (meetingId: number) => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

const WISPR_SYNC_PROMPT =
  'Read statera://skills/meeting-crm via MCP, scan my recent Wispr Flow notes or local .vtt/.srt call transcripts, mark any personal/family/therapy notes as is_private: true, and sync them cleanly via statera_meeting_ingest.';

export function MeetingImportModal({ onClose, onImported, onNotify }: Props) {
  const [title, setTitle] = useState('');
  const [source, setSource] = useState('wispr_flow');
  const [selfName, setSelfName] = useState('Owner');
  const [tagsRaw, setTagsRaw] = useState('');
  const [isPrivate, setIsPrivate] = useState(false);
  const [recordingConsent, setRecordingConsent] = useState(false);
  const [transcript, setTranscript] = useState('');
  const [saving, setSaving] = useState(false);
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    const onKey = (ev: KeyboardEvent) => {
      if (ev.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onClose]);

  const autoPrivateDetected =
    title.trim().toLowerCase().startsWith('[private]') ||
    title.toLowerCase().includes('therapy') ||
    title.toLowerCase().includes('therapist') ||
    tagsRaw
      .split(',')
      .map((s) => s.trim().toLowerCase())
      .some((t) => ['private', 'therapy', 'therapist', 'family', 'personal', 'medical', 'doctor', 'confidential'].includes(t));

  const onFilePick = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    if (file.size > 2_000_000) {
      onNotify('Transcript file exceeds the 2 MB limit', true);
      return;
    }
    try {
      const text = await file.text();
      setTranscript(text);
      if (!title.trim()) {
        setTitle(file.name.replace(/\.(vtt|srt|txt|md)$/i, ''));
      }
      if (file.name.toLowerCase().endsWith('.vtt')) setSource('vtt');
      else if (file.name.toLowerCase().endsWith('.srt')) setSource('srt');
    } catch {
      onNotify('Could not read the selected file', true);
    }
  };

  const needsRecordingConsent = source === 'zoom' || source === 'recording';

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!title.trim() || !transcript.trim()) return;
    if (needsRecordingConsent && !recordingConsent) {
      onNotify('§ 201 StGB: Please confirm all participants consented to recording before importing.', true);
      return;
    }
    setSaving(true);
    try {
      const tags = tagsRaw
        .split(',')
        .map((s) => s.trim())
        .filter(Boolean);
      const res = await postJson<{ outcome: { deduplicated: boolean; detail: { id: number } } }>(
        '/api/v3/meetings/ingest',
        {
          title: title.trim(),
          external_source: source,
          self_name: selfName.trim(),
          transcript,
          tags,
          has_audio_recording: needsRecordingConsent,
          recording_consent_confirmed: recordingConsent,
          ...(isPrivate ? { is_private: true } : {}),
        }
      );
      onNotify(res.outcome.deduplicated ? 'Already imported (deduplicated)' : 'Transcript imported and analyzed');
      await onImported(res.outcome.detail.id);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setSaving(false);
    }
  };

  const copyPrompt = async () => {
    try {
      await navigator.clipboard.writeText(WISPR_SYNC_PROMPT);
      setCopied(true);
      onNotify('Copied Wispr Flow MCP sync prompt');
      window.setTimeout(() => setCopied(false), 2000);
    } catch {
      onNotify('Clipboard unavailable; copy text manually', true);
    }
  };

  return createPortal(
    <div className="modal-backdrop" role="dialog" aria-modal="true" aria-labelledby="import-meeting-title">
      <button type="button" className="modal-scrim" aria-label="Close import dialog" onClick={onClose} tabIndex={-1} />
      <div className="modal-card" style={{ maxWidth: 640, width: '92vw', maxHeight: '88vh', overflowY: 'auto', padding: 20 }}>
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 12 }}>
          <h2 id="import-meeting-title" style={{ margin: 0, fontSize: 16 }}>
            Import Call Transcript or Notes
          </h2>
          <button type="button" className="btn btn-icon" aria-label="Close import dialog" onClick={onClose}>
            <X size={15} />
          </button>
        </div>

        <div
          style={{
            padding: '10px 12px',
            borderRadius: 10,
            background: 'var(--surface-2)',
            border: '1px solid var(--border)',
            marginBottom: 14,
            display: 'flex',
            flexDirection: 'column',
            gap: 6,
          }}
        >
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
            <strong style={{ fontSize: 12.5 }}>Auto-sync Wispr Flow via Claude Code, Cursor, or Codex</strong>
            <button type="button" className="btn btn-sm" onClick={() => void copyPrompt()}>
              {copied ? <Check size={12} /> : <Copy size={12} />} {copied ? 'Copied' : 'Copy MCP Prompt'}
            </button>
          </div>
          <code style={{ fontSize: 11.5, color: 'var(--ink-muted)', whiteSpace: 'pre-wrap' }}>{WISPR_SYNC_PROMPT}</code>
        </div>

        <form onSubmit={(e) => void submit(e)} style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(180px, 1fr))', gap: 10 }}>
            <div>
              <label htmlFor="imp-title" style={{ display: 'block', fontSize: 12, color: 'var(--ink-muted)', marginBottom: 4 }}>
                Meeting title
              </label>
              <input
                id="imp-title"
                className="input"
                required
                value={title}
                onChange={(e) => setTitle(e.target.value)}
                placeholder="Garden Hall Discovery Call"
              />
            </div>
            <div>
              <label htmlFor="imp-source" style={{ display: 'block', fontSize: 12, color: 'var(--ink-muted)', marginBottom: 4 }}>
                Source
              </label>
              <select id="imp-source" className="input" value={source} onChange={(e) => setSource(e.target.value)}>
                <option value="wispr_flow">Wispr Flow</option>
                <option value="manual">Manual Notes</option>
                <option value="vtt">WebVTT (.vtt)</option>
                <option value="srt">SRT (.srt)</option>
                <option value="zoom">Zoom / Google Meet (Audio Recording)</option>
                <option value="recording">Recorded Phone / Call Audio</option>
              </select>
            </div>
            <div>
              <label htmlFor="imp-self" style={{ display: 'block', fontSize: 12, color: 'var(--ink-muted)', marginBottom: 4 }}>
                Your speaker name
              </label>
              <input
                id="imp-self"
                className="input"
                value={selfName}
                onChange={(e) => setSelfName(e.target.value)}
                placeholder="Owner"
              />
            </div>
          </div>

          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(200px, 1fr))', gap: 10, alignItems: 'center' }}>
            <div>
              <label htmlFor="imp-tags" style={{ display: 'block', fontSize: 12, color: 'var(--ink-muted)', marginBottom: 4 }}>
                Tags (comma-separated)
              </label>
              <input
                id="imp-tags"
                className="input"
                value={tagsRaw}
                onChange={(e) => setTagsRaw(e.target.value)}
                placeholder="discovery, banquet"
              />
            </div>
            <div>
              <label htmlFor="imp-file" style={{ display: 'block', fontSize: 12, color: 'var(--ink-muted)', marginBottom: 4 }}>
                Or load .vtt / .srt / .txt file
              </label>
              <input id="imp-file" type="file" accept=".vtt,.srt,.txt,.md" onChange={(e) => void onFilePick(e)} />
            </div>
          </div>

          <label style={{ display: 'flex', alignItems: 'center', gap: 8, fontSize: 13, cursor: 'pointer' }}>
            <input
              type="checkbox"
              checked={isPrivate || autoPrivateDetected}
              disabled={autoPrivateDetected}
              onChange={(e) => setIsPrivate(e.target.checked)}
            />
            <Lock size={13} />
            <span>
              {autoPrivateDetected
                ? 'Auto-locked private from sensitive title or tag (kept strictly local)'
                : 'Mark private (never indexed in Ask, Brief, Recap Email, Intro Path, or MCP)'}
            </span>
          </label>

          {needsRecordingConsent && (
            <label
              style={{
                display: 'flex',
                alignItems: 'flex-start',
                gap: 8,
                fontSize: 12.5,
                padding: '8px 10px',
                borderRadius: 8,
                background: 'var(--surface-2)',
                border: '1px solid var(--warn)',
                cursor: 'pointer',
              }}
            >
              <input
                type="checkbox"
                checked={recordingConsent}
                onChange={(e) => setRecordingConsent(e.target.checked)}
                required
              />
              <span>
                <strong>§ 201 StGB Recording Consent:</strong> I confirm all participants explicitly consented to recording this conversation.
              </span>
            </label>
          )}

          <div>
            <label htmlFor="imp-transcript" style={{ display: 'block', fontSize: 12, color: 'var(--ink-muted)', marginBottom: 4 }}>
              Transcript or structured notes
            </label>
            <textarea
              id="imp-transcript"
              className="input"
              required
              rows={8}
              value={transcript}
              onChange={(e) => setTranscript(e.target.value)}
              placeholder="[00:01] Owner: Thanks for joining...&#10;[00:03] Anna Weber: I'll send the signed sheet on Friday."
            />
          </div>

          <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
            <button type="button" className="btn" onClick={onClose}>
              Cancel
            </button>
            <button type="submit" className="btn btn-primary" disabled={saving || !title.trim() || !transcript.trim()}>
              <Upload size={14} /> {saving ? 'Importing' : 'Import & Analyze'}
            </button>
          </div>
        </form>
      </div>
    </div>,
    document.body
  );
}
