import type { ResponsiveLayouts } from 'react-grid-layout';
import type { ViewportTier } from './useViewportProfile';

export const OVERVIEW_DEFAULT_LAYOUTS: ResponsiveLayouts<ViewportTier> = {
  superwide: [
    { i: 'revenue', x: 0, y: 0, w: 8, h: 6, minW: 5, minH: 5 },
    { i: 'bookings', x: 8, y: 0, w: 4, h: 6, minW: 3, minH: 4 },
    { i: 'attention', x: 12, y: 0, w: 6, h: 6, minW: 4, minH: 5 },
    { i: 'venues', x: 18, y: 0, w: 6, h: 6, minW: 4, minH: 5 },
    { i: 'pipeline', x: 0, y: 6, w: 8, h: 7, minW: 5, minH: 5 },
    { i: 'schedule', x: 8, y: 6, w: 8, h: 7, minW: 5, minH: 5 },
    { i: 'inbox', x: 16, y: 6, w: 8, h: 7, minW: 5, minH: 5 },
  ],
  ultrawide: [
    { i: 'revenue', x: 0, y: 0, w: 8, h: 6, minW: 5, minH: 5 },
    { i: 'bookings', x: 8, y: 0, w: 4, h: 6, minW: 3, minH: 4 },
    { i: 'attention', x: 12, y: 0, w: 4, h: 6, minW: 4, minH: 5 },
    { i: 'venues', x: 16, y: 0, w: 4, h: 6, minW: 4, minH: 5 },
    { i: 'pipeline', x: 0, y: 6, w: 7, h: 7, minW: 5, minH: 5 },
    { i: 'schedule', x: 7, y: 6, w: 7, h: 7, minW: 5, minH: 5 },
    { i: 'inbox', x: 14, y: 6, w: 6, h: 7, minW: 4, minH: 5 },
  ],
  wide: [
    { i: 'revenue', x: 0, y: 0, w: 8, h: 6, minW: 5, minH: 5 },
    { i: 'bookings', x: 8, y: 0, w: 4, h: 6, minW: 3, minH: 4 },
    { i: 'attention', x: 12, y: 0, w: 4, h: 6, minW: 4, minH: 5 },
    { i: 'pipeline', x: 0, y: 6, w: 10, h: 7, minW: 5, minH: 5 },
    { i: 'venues', x: 10, y: 6, w: 6, h: 7, minW: 4, minH: 5 },
    { i: 'schedule', x: 0, y: 13, w: 8, h: 7, minW: 5, minH: 5 },
    { i: 'inbox', x: 8, y: 13, w: 8, h: 7, minW: 5, minH: 5 },
  ],
  lg: [
    { i: 'revenue', x: 0, y: 0, w: 6, h: 6, minW: 4, minH: 5 },
    { i: 'bookings', x: 6, y: 0, w: 3, h: 6, minW: 3, minH: 4 },
    { i: 'attention', x: 9, y: 0, w: 3, h: 6, minW: 3, minH: 5 },
    { i: 'pipeline', x: 0, y: 6, w: 8, h: 7, minW: 4, minH: 5 },
    { i: 'venues', x: 8, y: 6, w: 4, h: 7, minW: 3, minH: 5 },
    { i: 'schedule', x: 0, y: 13, w: 6, h: 7, minW: 4, minH: 5 },
    { i: 'inbox', x: 6, y: 13, w: 6, h: 7, minW: 4, minH: 5 },
  ],
  md: [
    { i: 'revenue', x: 0, y: 0, w: 8, h: 6, minW: 4, minH: 5 },
    { i: 'bookings', x: 0, y: 6, w: 4, h: 5, minW: 3, minH: 4 },
    { i: 'attention', x: 4, y: 6, w: 4, h: 5, minW: 3, minH: 5 },
    { i: 'pipeline', x: 0, y: 11, w: 8, h: 7, minW: 4, minH: 5 },
    { i: 'venues', x: 0, y: 18, w: 8, h: 6, minW: 4, minH: 5 },
    { i: 'schedule', x: 0, y: 24, w: 8, h: 7, minW: 4, minH: 5 },
    { i: 'inbox', x: 0, y: 31, w: 8, h: 7, minW: 4, minH: 5 },
  ],
  sm: [
    { i: 'revenue', x: 0, y: 0, w: 4, h: 6, minW: 4, minH: 5 },
    { i: 'bookings', x: 0, y: 6, w: 4, h: 5, minW: 4, minH: 4 },
    { i: 'attention', x: 0, y: 11, w: 4, h: 6, minW: 4, minH: 5 },
    { i: 'pipeline', x: 0, y: 17, w: 4, h: 7, minW: 4, minH: 5 },
    { i: 'venues', x: 0, y: 24, w: 4, h: 6, minW: 4, minH: 5 },
    { i: 'schedule', x: 0, y: 30, w: 4, h: 7, minW: 4, minH: 5 },
    { i: 'inbox', x: 0, y: 37, w: 4, h: 7, minW: 4, minH: 5 },
  ],
};
