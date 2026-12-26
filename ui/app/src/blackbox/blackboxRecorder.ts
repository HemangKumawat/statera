import { record, type eventWithTime } from 'rrweb';
import { calc480pDimensions } from '../layout/useViewportProfile';

/**
 * RAM-only 30s pre-roll + 30s post-click app dashcam (0 bytes SSD while idling).
 *
 * - Default mode (`rrweb`): zero browser screen-share permission prompt, 10fps sampling
 *   (`100ms`), circular 10s checkout segments keeping 30-40s pre-roll in JS RAM (~1-2 MB),
 *   automatically masking passwords and `.statera-no-record` / `.statera-mask` regions.
 * - Optional mode (`video_480p_10fps`): captures user-approved tab/screen downscaled onto
 *   an offscreen `<canvas>` at 480p max-height @ 10fps using staggered overlapping 15s-30s
 *   dual-segment `MediaRecorder` cycles. Every segment starts with a fresh WebM EBML header
 *   and keyframe so exported video is ALWAYS 100% playable with zero dropped keyframes.
 */

export type ReplayMode = 'rrweb' | 'video_480p_10fps';

const CHECKOUT_MS = 10_000;
const MAX_IDLE_SEGMENTS = 4; // 30s-40s rolling pre-roll in RAM
const MAX_IDLE_SEGMENT_EVENTS = 1_500;
const MAX_CAPTURE_EVENTS = 4_500;
const VIDEO_SEGMENT_ROTATE_MS = 15_000; // staggered 15s rotation -> 15s-30s continuous keyframe-safe pre-roll
const MAX_VIDEO_CAPTURE_CHUNKS = 75; // <= 75s @ 1s/chunk

interface VideoSlot {
  mr: MediaRecorder;
  chunks: Blob[];
  startedAt: number;
  stopped: Promise<void>;
  resolveStopped: () => void;
}

export class RamDashcamRecorder {
  private segments: eventWithTime[][] = [[]];
  private capturing = false;
  private capturedEvents: eventWithTime[] = [];
  private stopRrweb: (() => void) | null = null;
  private approxBytes = 0;

  // Optional 480p@10fps keyframe-safe dual-segment MediaRecorder RAM ring
  private videoStream: MediaStream | null = null;
  private outStream: MediaStream | null = null;
  private videoEl: HTMLVideoElement | null = null;
  private canvasTimer: number | null = null;
  private videoRotateTimer: number | null = null;
  private videoMime = 'video/webm';
  private videoSlots: VideoSlot[] = [];
  private captureSlot: VideoSlot | null = null;
  private frozenVideoBlobs: Blob[] | null = null;
  private videoActive = false;

  startDomRing(): void {
    if (this.stopRrweb || typeof window === 'undefined') return;
    this.segments = [[]];
    this.approxBytes = 0;
    const handler = record({
      emit: (event, isCheckout) => {
        if (this.capturing && this.capturedEvents.length < MAX_CAPTURE_EVENTS) {
          this.capturedEvents.push(event);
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

  stopDomRing(): void {
    if (this.stopRrweb) {
      this.stopRrweb();
      this.stopRrweb = null;
    }
    this.segments = [[]];
    this.approxBytes = 0;
  }

  stopAll(): void {
    this.stopDomRing();
    this.stopVideoRing();
    this.capturedEvents = [];
    this.capturing = false;
  }

  private createVideoSlot(stream: MediaStream): VideoSlot {
    let resolveStopped = () => {};
    const stopped = new Promise<void>((res) => {
      resolveStopped = res;
    });
    const mr = new MediaRecorder(stream, {
      mimeType: this.videoMime,
      videoBitsPerSecond: 380_000,
    });
    const slot: VideoSlot = { mr, chunks: [], startedAt: Date.now(), stopped, resolveStopped };
    mr.ondataavailable = (ev) => {
      if (!ev.data || ev.data.size === 0) return;
      if (slot.chunks.length < MAX_VIDEO_CAPTURE_CHUNKS) {
        slot.chunks.push(ev.data);
      }
    };
    mr.onstop = () => slot.resolveStopped();
    mr.onerror = () => slot.resolveStopped();
    mr.start(1_000);
    return slot;
  }

  private stopVideoSlot(slot: VideoSlot | null): Promise<void> {
    if (!slot) return Promise.resolve();
    if (slot.mr.state === 'inactive') {
      slot.resolveStopped();
      return slot.stopped;
    }
    return new Promise((resolve) => {
      let done = false;
      const finish = () => {
        if (done) return;
        done = true;
        resolve();
      };
      const timer = window.setTimeout(finish, 800);
      void slot.stopped.then(() => {
        window.clearTimeout(timer);
        finish();
      });
      try {
        slot.mr.stop();
      } catch {
        window.clearTimeout(timer);
        slot.resolveStopped();
        finish();
      }
    });
  }

  private startVideoCycle(): void {
    if (!this.outStream || !this.videoActive) return;
    this.clearVideoRotateTimer();
    const first = this.createVideoSlot(this.outStream);
    this.videoSlots = [first];
    this.videoRotateTimer = window.setInterval(() => {
      if (!this.outStream || !this.videoActive || this.capturing) return;
      if (this.videoSlots.length >= 2) {
        const retired = this.videoSlots.shift();
        if (retired) void this.stopVideoSlot(retired);
      }
      this.videoSlots.push(this.createVideoSlot(this.outStream));
    }, VIDEO_SEGMENT_ROTATE_MS);
  }

  private clearVideoRotateTimer(): void {
    if (this.videoRotateTimer !== null) {
      window.clearInterval(this.videoRotateTimer);
      this.videoRotateTimer = null;
    }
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
      this.videoMime = MediaRecorder.isTypeSupported('video/webm;codecs=vp9')
        ? 'video/webm;codecs=vp9'
        : MediaRecorder.isTypeSupported('video/webm;codecs=vp8')
          ? 'video/webm;codecs=vp8'
          : 'video/webm';
      this.videoActive = true;
      if (this.capturing && !this.captureSlot) {
        this.captureSlot = this.createVideoSlot(outStream);
      } else {
        this.startVideoCycle();
      }
      track.addEventListener('ended', () => this.stopVideoRing());
      return true;
    } catch {
      this.stopVideoRing();
      return false;
    }
  }

  stopVideoRing(): void {
    this.clearVideoRotateTimer();
    if (this.canvasTimer !== null) {
      window.clearInterval(this.canvasTimer);
      this.canvasTimer = null;
    }
    for (const slot of this.videoSlots) {
      void this.stopVideoSlot(slot);
    }
    this.videoSlots = [];
    if (this.captureSlot) {
      void this.stopVideoSlot(this.captureSlot);
      this.captureSlot = null;
    }
    this.frozenVideoBlobs = null;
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
    this.videoActive = false;
  }

  isVideo480pActive(): boolean {
    return this.videoActive;
  }

  /** Lock the 15s-30s pre-roll buffer and begin accumulating the 30s post-click tail in RAM. */
  beginPostClickCapture(): void {
    const preEvents = this.segments.flat();
    this.capturedEvents = preEvents.slice(-MAX_CAPTURE_EVENTS);
    this.frozenVideoBlobs = null;
    if (this.videoActive) {
      this.clearVideoRotateTimer();
      // Promote oldest complete-header slot (15s-30s pre-roll) into active capture slot
      this.captureSlot = this.videoSlots.shift() ?? (this.outStream ? this.createVideoSlot(this.outStream) : null);
      for (const spare of this.videoSlots) {
        void this.stopVideoSlot(spare);
      }
      this.videoSlots = [];
    }
    this.capturing = true;
  }

  /** Freeze the post-click window at 30s (or on Stop Early) without discarding captured frames. */
  freezeCapture(): void {
    this.capturing = false;
    if (this.captureSlot) {
      const slot = this.captureSlot;
      void this.stopVideoSlot(slot).then(() => {
        if (this.captureSlot === slot) {
          this.frozenVideoBlobs = [...slot.chunks];
        }
      });
    }
  }

  /** Finalize capture and return either keyframe-safe `video_480p_10fps` data URL or `rrweb` JSON. */
  async finishCapture(): Promise<{ mode: ReplayMode; payload: string; eventCount: number }> {
    this.capturing = false;
    const activeSlot = this.captureSlot ?? (this.videoActive ? this.videoSlots.shift() ?? null : null);
    if (this.videoActive && (activeSlot || this.frozenVideoBlobs)) {
      this.captureSlot = null;
      if (activeSlot) {
        await this.stopVideoSlot(activeSlot);
      }
      const blobs = this.frozenVideoBlobs ?? activeSlot?.chunks ?? [];
      this.frozenVideoBlobs = null;
      if (this.videoActive) this.startVideoCycle();
      if (blobs.length > 0) {
        const blob = new Blob(blobs, { type: this.videoMime });
        const dataUrl = await blobToDataUrl(blob);
        return {
          mode: 'video_480p_10fps',
          payload: JSON.stringify({ data_url: dataUrl, fps: 10, max_height: 480 }),
          eventCount: this.capturedEvents.length,
        };
      }
    }
    const events = this.capturedEvents;
    this.capturedEvents = [];
    return {
      mode: 'rrweb',
      payload: JSON.stringify(events),
      eventCount: events.length,
    };
  }

  cancelCapture(): void {
    this.capturing = false;
    this.capturedEvents = [];
    this.frozenVideoBlobs = null;
    if (this.captureSlot) {
      const slot = this.captureSlot;
      this.captureSlot = null;
      void this.stopVideoSlot(slot);
      if (this.videoActive) this.startVideoCycle();
    }
  }

  approxRamBytes(): number {
    let vidBytes = 0;
    for (const s of this.videoSlots) {
      for (const b of s.chunks) vidBytes += b.size;
    }
    if (this.captureSlot) {
      for (const b of this.captureSlot.chunks) vidBytes += b.size;
    }
    return this.approxBytes + vidBytes;
  }

  preRollSeconds(): number {
    if (this.videoActive && this.videoSlots.length > 0) {
      return Math.min(30, Math.max(0, Math.round((Date.now() - this.videoSlots[0].startedAt) / 1_000)));
    }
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
