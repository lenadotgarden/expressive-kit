/** Reactive Material window classes. `expanded` (>= 840 px) is where overlays switch from phone sheets to dialogs. */
class Viewport {
  expanded = $state(typeof matchMedia === 'undefined' ? false : matchMedia('(min-width: 840px)').matches);
  /** A finger is the main pointer: hide keyboard hints, keep long-press hints. */
  coarse = $state(typeof matchMedia === 'undefined' ? false : matchMedia('(pointer: coarse)').matches);
}
export const viewport = new Viewport();

if (typeof matchMedia !== 'undefined') {
  matchMedia('(min-width: 840px)').addEventListener('change', (e) => {
    viewport.expanded = e.matches;
  });
  matchMedia('(pointer: coarse)').addEventListener('change', (e) => {
    viewport.coarse = e.matches;
  });
}
