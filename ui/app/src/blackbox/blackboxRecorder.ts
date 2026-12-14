import { record, type eventWithTime } from 'rrweb';
import { calc480pDimensions } from '../layout/useViewportProfile';

/**
 * RAM-only 30s pre-roll + 30s post-click app dashcam (0 bytes SSD while idling).
 *
 * - Default mode (`rrweb`): zero browser screen-share permission prompt, 10fps sampling
 *   (`100ms`), circular 10s checkout segments keeping 30–40s pre-roll in JS RAM (~1–2 MB),
 *   automatically masking passwords and `.statera-no-record` / `.statera-mask` regions.
 * - Optional mode (`video_480p_10fps`): captures user-approved tab/screen downscaled onto
 *   an offscreen `<canvas>` at 480p max-height (preserving exact ultrawide/portrait aspect
 *   ratio) @ 10fps into a circular 30-second RAM MediaRecorder chunk ring.
 */

export type ReplayMode = 'rrweb' | 'video_480p_10fps';

const CHECKOUT_MS = 10_000;
const MAX_IDLE_SEGMENTS = 4; // 30s–40s rolling pre-roll in RAM
const MAX_IDLE_SEGMENT_EVENTS = 1_500;
const MAX_CAPTURE_EVENTS = 4_500;
const MAX_VIDEO_CAPTURE_CHUNKS = 70; // <= 70s @ 1s/chunk

export class RamDashcamRecorder {
  private segments: eventWithTime[][] = [[]];
  private capturing = false;
  private capturedEvents: eventWithTime[] = [];
  private stopRrweb: (() => void) | null = null;
  private approxBytes = 0;

  // Optional 480p@10fps MediaRecorder RAM ring
  private videoStream: MediaStream | null = null;
  private outStream: MediaStream | null = null;
  private videoEl: HTMLVideoElement | null = null;
  private canvasTimer: number | null = null;
  private mediaRecorder: MediaRecorder | null = null;
  private videoInitChunk: Blob | null = null;
  private videoRingChunks: Array<{ ts: number; blob: Blob }> = [];
  private videoCaptureChunks: Blob[] = [];
  private videoActive = false;

  startDomRing(): void {
    if (this.stopRrweb || typeof window === 'undefined') return;
    this.segments = [[]];
    this.approxBytes = 0;
    const handler = record({
      emit: (event, isCheckout) => {
        if (this.capturing) {
          if (this.capturedEvents.length < MAX_CAPTURE_EVENTS) {
            this.capturedEvents.push(event);
          }
          return;
        }
        if (isCheckout) {
          this.segments.push([event]);
          while (this.segments.length > MAX_IDLE_SEGMENTS) {
            this.segments.shift();
          }
        } else {
          if (this.segments.length === 0) this.segments.push([]);
          const tail = this.segments[this.segments.length - 1];
          if (tail.length < MAX_IDLE_SEGMENT_EVENTS) {
            tail.push(event);
          }
        }
        this.recalcBytes();
      },
      checkoutEveryNms: CHECKOUT_MS,
      blockClass: 'statera-no-record',
      maskTextClass: 'statera-mask',
      maskInputOptions: { password: true },
      sampling: {
        mousemove: 100, // 10 fps
        scroll: 100,
        input: 'last',
        media: 800,
      },
    });
    this.stopRrweb = handler ?? null;
  }

  stopAll(): void {
    if (this.stopRrweb) {
      this.stopRrweb();
      this.stopRrweb = null;
    }
    this.stopVideoRing();
    this.segments = [[]];
    this.capturedEvents = [];
    this.capturing = false;
    this.approxBytes = 0;
  }

  async enable480pVideoRing(viewportW: number, viewportH: number): Promise<boolean> {
    if (typeof navigator === 'undefined' || !navigator.mediaDevices?.getDisplayMedia) {
      return false;
    }
    this.stopVideoRing();
    try {
      const display = await navigator.mediaDevices.getDisplayMedia({
        video: { frameRate: { ideal: 10, max: 10 } },
        audio: false,
      });
      this.videoStream = display;
      const track = display.getVideoTracks()[0];
      const settings = track?.getSettings();
      const srcW = settings?.width || viewportW;
      const srcH = settings?.height || viewportH;
      const target = calc480pDimensions(srcW, srcH);

      const videoEl = document.createElement('video');
      videoEl.srcObject = display;
      videoEl.muted = true;
      this.videoEl = videoEl;
      await videoEl.play();

      const canvas = document.createElement('canvas');
      canvas.width = target.width;
      canvas.height = target.height;
      const ctx = canvas.getContext('2d');
      this.canvasTimer = window.setInterval(() => {
        if (ctx && videoEl.readyState >= 2) {
          ctx.drawImage(videoEl, 0, 0, target.width, target.height);
        }
      }, 100); // exact 10 fps

      const outStream = canvas.captureStream(10);
      this.outStream = outStream;
      const mime = MediaRecorder.isTypeSupported('video/webm;codecs=vp9')
        ? 'video/webm;codecs=vp9'
        : 'video/webm';
      const mr = new MediaRecorder(outStream, {
        mimeType: mime,
        videoBitsPerSecond: 380_000,
      });
      this.videoInitChunk = null;
      this.videoRingChunks = [];
      mr.ondataavailable = (ev) => {
        if (!ev.data || ev.data.size === 0) return;
        const now = Date.now();
        if (!this.videoInitChunk) {
          this.videoInitChunk = ev.data;
          if (this.capturing && this.videoCaptureChunks.length === 0) {
            this.videoCaptureChunks.push(ev.data);
          }
          return;
        }
        if (this.capturing) {
          if (this.videoCaptureChunks.length < MAX_VIDEO_CAPTURE_CHUNKS) {
            this.videoCaptureChunks.push(ev.data);
          }
          return;
        }
        this.videoRingChunks.push({ ts: now, blob: ev.data });
        const cutoff = now - 31_000;
        while (this.videoRingChunks.length > 1 && this.videoRingChunks[0].ts < cutoff) {
          this.videoRingChunks.shift();
        }
      };
      mr.start(1_000);
      this.mediaRecorder = mr;
      this.videoActive = true;
      track.addEventListener('ended', () => this.stopVideoRing());
      return true;
    } catch {
      this.stopVideoRing();
      return false;
    }
  }

  stopVideoRing(): void {
    if (this.canvasTimer !== null) {
      window.clearInterval(this.canvasTimer);
      this.canvasTimer = null;
    }
    if (this.mediaRecorder && this.mediaRecorder.state !== 'inactive') {
      try {
        this.mediaRecorder.stop();
      } catch {
        // Ignore stop race
      }
    }
    this.mediaRecorder = null;
    if (this.outStream) {
      for (const t of this.outStream.getTracks()) t.stop();
      this.outStream = null;
    }
    if (this.videoEl) {
      try {
        this.videoEl.pause();
        this.videoEl.srcObject = null;
      } catch {
        // Ignore teardown race
      }
      this.videoEl = null;
    }
    if (this.videoStream) {
      for (const t of this.videoStream.getTracks()) t.stop();
      this.videoStream = null;
    }
    this.videoInitChunk = null;
    this.videoRingChunks = [];
    this.videoCaptureChunks = [];
    this.videoActive = false;
  }

  isVideo480pActive(): boolean {
    return this.videoActive;
  }

  /** Lock the 30s pre-roll buffer and begin accumulating the 30s post-click tail in RAM. */
  beginPostClickCapture(): void {
    const preEvents = this.segments.flat();
    this.capturedEvents = preEvents.slice(-MAX_CAPTURE_EVENTS);
    this.videoCaptureChunks = [
      ...(this.videoInitChunk ? [this.videoInitChunk] : []),
      ...this.videoRingChunks.map((c) => c.blob),
    ];
    this.capturing = true;
  }

  /** Freeze the post-click window at 30s (or on Stop Early) without discarding captured frames. */
  freezeCapture(): void {
    this.capturing = false;
  }

  /** Finalize capture and return either `video_480p_10fps` data URL or `rrweb` event JSON. */
  async finishCapture(): Promise<{ mode: ReplayMode; payload: string; eventCount: number }> {
    this.capturing = false;
    if (this.videoActive && this.videoCaptureChunks.length > 0) {
      const blob = new Blob(this.videoCaptureChunks, { type: 'video/webm' });
      const dataUrl = await blobToDataUrl(blob);
      this.videoCaptureChunks = [];
      return {
        mode: 'video_480p_10fps',
        payload: JSON.stringify({ data_url: dataUrl, fps: 10, max_height: 480 }),
        eventCount: this.capturedEvents.length,
      };
    }
    const events = this.capturedEvents;
    this.capturedEvents = [];
    // Keep last segment warm for immediate next capture
    this.segments = [[]];
    return {
      mode: 'rrweb',
      payload: JSON.stringify(events),
      eventCount: events.length,
    };
  }

  cancelCapture(): void {
    this.capturing = false;
    this.capturedEvents = [];
    this.videoCaptureChunks = [];
  }

  approxRamBytes(): number {
    const vidBytes =
      (this.videoInitChunk?.size ?? 0) + this.videoRingChunks.reduce((s, c) => s + c.blob.size, 0);
    return this.approxBytes + vidBytes;
  }

  preRollSeconds(): number {
    const flat = this.segments.flat();
    if (flat.length < 2) return 0;
    const spanMs = Math.max(0, flat[flat.length - 1].timestamp - flat[0].timestamp);
    return Math.min(30, Math.round(spanMs / 1_000));
  }

  private recalcBytes(): void {
    let count = 0;
    for (const seg of this.segments) count += seg.length;
    this.approxBytes = count * 420;
  }
}

export function blobToDataUrl(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onloadend = () => resolve(String(reader.result ?? ''));
    reader.onerror = () => reject(new Error('Failed to encode media blob'));
    reader.readAsDataURL(blob);
  });
}
