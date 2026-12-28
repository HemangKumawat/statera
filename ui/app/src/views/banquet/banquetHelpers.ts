import type { BanquetBooking, VenueSpace } from '../../types';

export const TODAY_ISO = new Intl.DateTimeFormat('en-CA', { timeZone: 'Europe/Berlin' }).format(new Date());

export const SEATING_STYLES = [
  { key: 'bankett', label: 'Bankett (Runde Tische)' },
  { key: 'parlament', label: 'Parlament' },
  { key: 'u_form', label: 'U-Form' },
  { key: 'theater', label: 'Theater / Reihen' },
  { key: 'stehempfang', label: 'Stehempfang' },
] as const;

export interface BanquetArchiveFilters {
  from: string;
  to: string;
  includeInactive: boolean;
  stateFilter: string;
  searchQuery: string;
}

export const DEFAULT_ARCHIVE_FILTERS: BanquetArchiveFilters = {
  from: '',
  to: '',
  includeInactive: false,
  stateFilter: '',
  searchQuery: '',
};

export function normalizeSeatingKey(raw?: string): string {
  return (raw ?? '').trim().toLowerCase().replace(/[-\s]+/g, '_');
}

export function findRoomForBooking(
  venues: VenueSpace[],
  venueName: string,
  roomName: string
): VenueSpace | undefined {
  const vn = venueName.trim().toLowerCase();
  const rn = roomName.trim().toLowerCase();
  return venues.find(
    (v) => v.venue_name.trim().toLowerCase() === vn && v.room_name.trim().toLowerCase() === rn
  );
}

export function resolveSeatingCapacity(
  room: VenueSpace | undefined,
  seatingStyle?: string
): { limit: number; label: string } | null {
  if (!room) return null;
  const norm = normalizeSeatingKey(seatingStyle);
  const byStyle = room.capacity_by_seating ?? {};
  if (norm && typeof byStyle[norm] === 'number' && byStyle[norm] > 0) {
    const matched = SEATING_STYLES.find((s) => s.key === norm);
    return { limit: byStyle[norm], label: matched ? matched.label : seatingStyle!.trim() };
  }
  const fallback =
    norm.includes('steh') || norm.includes('stand')
      ? room.capacity_standing
      : room.capacity_seated > 0
        ? room.capacity_seated
        : room.capacity_standing;
  if (fallback > 0) {
    const label = norm.includes('steh') || norm.includes('stand') ? 'Stehempfang' : 'Raum-Kapazität';
    return { limit: fallback, label };
  }
  return null;
}

export function getCapacityWarning(
  room: VenueSpace | undefined,
  seatingStyle: string | undefined,
  guests: number
): string | null {
  if (!guests || guests <= 0) return null;
  const cap = resolveSeatingCapacity(room, seatingStyle);
  if (!cap || guests <= cap.limit) return null;
  return `${guests} Gäste übersteigen ${cap.label} (${cap.limit}p) für ${room?.room_name ?? 'Raum'}`;
}

export function formatRoomSummary(room: VenueSpace): string {
  const parts: string[] = [];
  if (room.area_sqm && room.area_sqm > 0) {
    parts.push(`${Math.round(room.area_sqm)} m²`);
  }
  if (room.capacity_seated > 0) {
    parts.push(`${room.capacity_seated} sitzend`);
  } else if (room.capacity_standing > 0) {
    parts.push(`${room.capacity_standing} stehend`);
  }
  const caps = room.capacity_by_seating ?? {};
  const extras = SEATING_STYLES
    .filter((s) => typeof caps[s.key] === 'number' && caps[s.key] > 0)
    .slice(0, 3)
    .map((s) => `${s.label.split(' ')[0]} ${caps[s.key]}`);
  if (extras.length > 0) {
    parts.push(extras.join(' · '));
  }
  return parts.join(' · ');
}

export function roomsOverlapWithBlocks(
  roomA: string,
  roomB: string,
  venueRooms: VenueSpace[]
): boolean {
  const expand = (name: string): Set<string> => {
    const out = new Set<string>();
    const norm = name.trim().toLowerCase();
    if (!norm) return out;
    out.add(norm);
    const parts = norm.split(/[+&/]/).map((p) => p.trim()).filter(Boolean);
    for (const part of parts) out.add(part);
    for (const vr of venueRooms) {
      const vrNorm = vr.room_name.trim().toLowerCase();
      if (vrNorm === norm || parts.includes(vrNorm)) {
        for (const blk of vr.blocks_rooms ?? []) {
          const bNorm = blk.trim().toLowerCase();
          if (bNorm) out.add(bNorm);
        }
      }
    }
    return out;
  };
  const setA = expand(roomA);
  const setB = expand(roomB);
  for (const x of setA) {
    if (setB.has(x)) return true;
  }
  return false;
}

export function matchesArchiveFilters(
  b: BanquetBooking,
  f: BanquetArchiveFilters,
  applyInactiveRule: boolean
): boolean {
  const dayFrom = (b.occ_from || '').slice(0, 10);
  const dayUntil = (b.occ_until || b.occ_from || '').slice(0, 10);
  if (f.from && dayUntil && dayUntil < f.from) return false;
  if (f.to && dayFrom && dayFrom > f.to) return false;
  const st = f.stateFilter.trim().toLowerCase();
  if (st && b.state.toLowerCase() !== st) return false;
  if (applyInactiveRule && !f.includeInactive && !st) {
    if (b.state === 'storniert' || b.state === 'abgeschlossen') return false;
    if (!f.from && dayUntil && dayUntil < TODAY_ISO) return false;
  }
  const q = f.searchQuery.trim().toLowerCase();
  if (q) {
    const hay = `${b.va_number ?? ''} ${b.title} ${b.contact_name} ${b.venue_name} ${b.room_name} ${b.event_type} ${b.notes}`.toLowerCase();
    if (!hay.includes(q)) return false;
  }
  return true;
}

export function buildBanquetFilterQuery(f: BanquetArchiveFilters, selectedVenue: string): string {
  const qs = new URLSearchParams();
  if (f.from) qs.set('from', f.from);
  if (f.to) qs.set('to', f.to);
  if (f.includeInactive) qs.set('include_inactive', 'true');
  if (f.stateFilter) qs.set('state', f.stateFilter);
  if (selectedVenue && selectedVenue !== 'ALL') qs.set('venue', selectedVenue);
  if (f.searchQuery.trim()) qs.set('q', f.searchQuery.trim());
  const str = qs.toString();
  return str ? `?${str}` : '';
}
