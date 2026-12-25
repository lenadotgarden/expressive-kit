/**
 * Built-in strings of the design system (close buttons, month steppers, "Loading"...). English is the default,
 * used by the gallery; an app calls `setUiLabels()` once (and again when its language changes) with its own
 * translations, so no component announces English in a French UI. Every component also takes a prop that wins.
 */
export const DEFAULT_UI_LABELS = {
  close: 'Close',
  clear: 'Clear',
  closeSearch: 'Close search',
  search: 'Search',
  dismiss: 'Dismiss',
  remove: 'Remove',
  loading: 'Loading',
  menu: 'Menu',
  actions: 'Actions',
  moreOptions: 'More options',
  primaryNav: 'Primary',
  expandNav: 'Expand navigation',
  collapseNav: 'Collapse navigation',
  prevMonth: 'Previous month',
  nextMonth: 'Next month',
  chooseDate: 'Choose date',
  chooseTime: 'Choose time',
  hours: 'Hours',
  minutes: 'Minutes',
  ampm: 'AM or PM',
  sheetHandle: 'Resize or dismiss sheet. Arrow up expands, arrow down collapses.',
  less: 'Less',
  more: 'More',
  holdHint: 'Press and hold for the label',
} as const;
export type UiLabels = { -readonly [K in keyof typeof DEFAULT_UI_LABELS]: string };

export const uiLabels: UiLabels = $state({ ...DEFAULT_UI_LABELS });

/** Replace some or all built-in strings (reactive). */
export function setUiLabels(next: Partial<UiLabels>): void {
  Object.assign(uiLabels, next);
}
