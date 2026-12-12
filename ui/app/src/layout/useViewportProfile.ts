import { useEffect, useState } from 'react';

export type ViewportTier = 'sm' | 'md' | 'lg' | 'wide' | 'ultrawide' | 'superwide';
export type ViewportOrientation = 'portrait' | 'landscape' | 'ultrawide' | 'superwide';

export interface ViewportProfile {
  width: number;
  height: number;
  dpr: number;
  aspectRatio: number;
  aspectLabel: string;
  tier: ViewportTier;
  orientation: ViewportOrientation;
  cols: number;
}

export const ADAPTIVE_BREAKPOINTS: Record<ViewportTier, number> = {
  superwide: 2560,
  ultrawide: 1920,
  wide: 1440,
  lg: 1024,
  md: 640,
  sm: 0,
};

export const ADAPTIVE_COLS: Record<ViewportTier, number> = {
  superwide: 24,
  ultrawide: 20,
  wide: 16,
  lg: 12,
  md: 8,
  sm: 4,
};

export function classifyViewport(width: number, height: number, dpr = 1): ViewportProfile {
  const safeW = Math.max(320, Math.round(width));
  const safeH = Math.max(320, Math.round(height));
  const aspectRatio = Number((safeW / safeH).toFixed(2));
  const tier: ViewportTier =
    safeW >= 2560
      ? 'superwide'
      : safeW >= 1920
        ? 'ultrawide'
        : safeW >= 1440
          ? 'wide'
          : safeW >= 1024
            ? 'lg'
            : safeW >= 640
              ? 'md'
              : 'sm';

  const orientation: ViewportOrientation =
    aspectRatio >= 2.7
      ? 'superwide'
      : aspectRatio >= 2.0
        ? 'ultrawide'
        : safeH > safeW
          ? 'portrait'
          : 'landscape';

  const aspectLabel =
    aspectRatio >= 3.0
      ? '32:9'
      : aspectRatio >= 2.15
        ? '21:9'
        : aspectRatio >= 1.65
          ? '16:9'
          : aspectRatio >= 1.45
            ? '16:10'
            : aspectRatio >= 1.15
              ? '4:3'
              : safeH > safeW
                ? 'Portrait'
                : 'Square';

  return {
    width: safeW,
    height: safeH,
    dpr,
    aspectRatio,
    aspectLabel,
    tier,
    orientation,
    cols: ADAPTIVE_COLS[tier],
  };
}

/**
 * Deterministic 480p max-height dimension calculator preserving exact aspect ratio across
 * portrait phones, standard 16:9 laptops, 21:9 ultrawides, and 32:9 super-ultrawides.
 * Always produces even integers compatible with VP8/VP9/H.264 encoders.
 */
export function calc480pDimensions(width: number, height: number): { width: number; height: number } {
  const safeW = Math.max(2, width);
  const safeH = Math.max(2, height);
  const targetH = Math.min(480, safeH);
  const rawW = Math.round((safeW * targetH) / safeH);
  const cappedW = Math.min(1920, Math.max(160, rawW));
  const even = (n: number) => Math.max(2, n - (n % 2));
  return { width: even(cappedW), height: even(Math.round(targetH)) };
}

export function useViewportProfile(): ViewportProfile {
  const read = () =>
    typeof window === 'undefined'
      ? classifyViewport(1440, 900, 1)
      : classifyViewport(window.innerWidth, window.innerHeight, window.devicePixelRatio || 1);

  const [profile, setProfile] = useState<ViewportProfile>(read);

  useEffect(() => {
    const sync = () => {
      const next = read();
      setProfile(next);
      document.documentElement.setAttribute('data-viewport-tier', next.tier);
      document.documentElement.setAttribute('data-orientation', next.orientation);
    };
    sync();
    window.addEventListener('resize', sync, { passive: true });
    window.addEventListener('orientationchange', sync, { passive: true });
    return () => {
      window.removeEventListener('resize', sync);
      window.removeEventListener('orientationchange', sync);
    };
  }, []);

  return profile;
}
