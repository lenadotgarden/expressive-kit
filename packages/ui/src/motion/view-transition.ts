import { motion } from './settings.svelte';

export interface ViewTransitionOptions {
  /** Transition types (Safari 18.2+/Chrome 125+), usable as `:active-view-transition-type(x)`. */
  types?: string[];
  /** Called once the animation is over (or was skipped/aborted): remove temporary `view-transition-name`s here. */
  onfinished?: () => void;
}

type VTDocument = Document & {
  startViewTransition?: (
    cb: (() => void | Promise<void>) | { update: () => void | Promise<void>; types?: string[] },
  ) => {
    finished: Promise<void>;
    updateCallbackDone: Promise<void>;
    ready: Promise<void>;
    skipTransition(): void;
  };
};

/**
 * Run a DOM/state update inside a same-document View Transition when supported and motion is allowed;
 * otherwise just run it. Always resolves after the update ran.
 */
export async function viewTransition(
  update: () => void | Promise<void>,
  opts: ViewTransitionOptions = {},
): Promise<void> {
  const doc = (typeof document === 'undefined' ? undefined : document) as VTDocument | undefined;
  if (!doc?.startViewTransition || motion.reduced) {
    await update();
    opts.onfinished?.();
    return;
  }
  try {
    const t = opts.types?.length
      ? doc.startViewTransition({ update, types: opts.types })
      : doc.startViewTransition(update);
    // `ready` rejects when a newer transition replaces this one (fast taps on the tab bar): nobody awaits it, and an
    // unhandled rejection is noise (WKWebView logs every one).
    t.ready.catch(() => undefined);
    t.finished.then(
      () => opts.onfinished?.(),
      () => opts.onfinished?.(),
    );
    await t.updateCallbackDone;
  } catch {
    /* an aborted transition must not break the app */
    opts.onfinished?.();
  }
}
