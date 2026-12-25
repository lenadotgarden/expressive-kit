import { getContext, setContext } from 'svelte';

const KEY = Symbol('kit.screen-active');

/** Called by a keep-alive wrapper: `fn` says whether the screen under it is on show. */
export function setScreenActive(fn: () => boolean): void {
  setContext(KEY, fn);
}

/** For `live()`: a getter, or undefined outside a keep-alive screen (always active). */
export function screenActive(): (() => boolean) | undefined {
  try {
    return getContext<(() => boolean) | undefined>(KEY);
  } catch {
    return undefined; // not inside a component (tests, `$effect.root`): always active
  }
}
