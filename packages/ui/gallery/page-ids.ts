/** Route ids of the gallery pages (shared by the router and the Playwright smoke test). */
export const PAGE_IDS = [
  'foundations',
  'buttons',
  'actions',
  'selection',
  'inputs',
  'navigation',
  'containment',
  'overlays',
  'progress',
  'insights',
] as const;
export type PageId = (typeof PAGE_IDS)[number];
