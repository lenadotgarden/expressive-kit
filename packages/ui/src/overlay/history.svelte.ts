import { untrack } from 'svelte';
import { openOverlay } from './history';

/**
 * Give an overlay a history entry while it is open (call during component initialisation).
 * `close` sets the overlay's own `open` flag to false and runs its `onclose`; it is called when the user goes back.
 */
export function overlayHistory(isOpen: () => boolean, close: () => void): void {
  $effect(() => {
    if (!isOpen()) return;
    return openOverlay(close);
  });
}

/**
 * A multi-step flow (wizard, onboarding): every step forward adds a history entry, so back goes to the previous step
 * with everything typed so far still in place instead of leaving the flow. Moving back with the flow's own button
 * walks the entry back too. `active` turns it off (flow closed or finished).
 */
export function stepHistory(opts: {
  step: () => number;
  setStep: (n: number) => void;
  active?: () => boolean;
  /** Stop reacting to back (the flow is being left on purpose). */
  leaving?: () => boolean;
}): void {
  const releases: Array<() => void> = [];
  $effect(() => {
    const s = opts.step();
    const on = opts.active ? opts.active() : true;
    untrack(() => {
      const want = on ? s : 0;
      while (releases.length < want) {
        releases.push(
          openOverlay(() => {
            releases.pop();
            if (!opts.leaving?.()) opts.setStep(releases.length);
          }),
        );
      }
      while (releases.length > want) releases.pop()!();
    });
  });
  $effect(() => () => {
    for (const r of releases.splice(0).reverse()) r();
  });
}
