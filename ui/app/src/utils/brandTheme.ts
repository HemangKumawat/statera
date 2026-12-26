import { useEffect, useState } from 'react';

const HEX_RE = /^#[0-9A-Fa-f]{6}$/;

function parseHexRgb(hex: string): [number, number, number] | null {
  if (!HEX_RE.test(hex)) return null;
  return [
    Number.parseInt(hex.slice(1, 3), 16),
    Number.parseInt(hex.slice(3, 5), 16),
    Number.parseInt(hex.slice(5, 7), 16),
  ];
}

function darkenRgb(r: number, g: number, b: number, factor = 0.84): string {
  const toHex = (n: number) => Math.max(0, Math.min(255, Math.round(n * factor))).toString(16).padStart(2, '0');
  return `#${toHex(r)}${toHex(g)}${toHex(b)}`;
}

export function applyBrandTheme(brandColor?: string | null): void {
  const root = document.documentElement;
  const clean = (brandColor ?? '').trim();
  const rgb = parseHexRgb(clean);
  if (!rgb) {
    root.style.removeProperty('--brand');
    root.style.removeProperty('--brand-hover');
    root.style.removeProperty('--brand-soft');
    return;
  }
  const [r, g, b] = rgb;
  root.style.setProperty('--brand', clean);
  root.style.setProperty('--brand-hover', darkenRgb(r, g, b));
  root.style.setProperty('--brand-soft', `rgba(${r}, ${g}, ${b}, 0.12)`);
}

export interface PublicBranding {
  name: string;
  brand_color: string;
  brand_logo_url: string;
}

export function usePublicBranding(): PublicBranding | null {
  const [branding, setBranding] = useState<PublicBranding | null>(null);
  useEffect(() => {
    let alive = true;
    void fetch('/api/v2/public/branding')
      .then((r) => (r.ok ? r.json() : null))
      .then((j: { ok?: boolean; branding?: PublicBranding } | null) => {
        if (!alive || !j?.branding) return;
        setBranding(j.branding);
        applyBrandTheme(j.branding.brand_color);
      })
      .catch(() => {});
    return () => { alive = false; };
  }, []);
  return branding;
}
