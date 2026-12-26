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

/**
 * Run `cb` in a task of its own once the screen change on show has painted: after the active View Transition has
 * finished (or, without one, after the next frame). Heavy work started by a screen change (recomputing the queries of
 * the tab that came back) belongs here, never in the transition's update callback: the page is frozen until it returns.
 */
export function afterTransition(cb: () => void): void {
  const later = () => {
    if (typeof requestAnimationFrame === 'undefined') setTimeout(cb, 0);
    else requestAnimationFrame(() => setTimeout(cb, 0));
  };
  const vt =
    typeof document === 'undefined'
      ? undefined
      : (document as { activeViewTransition?: { finished: Promise<unknown> } }).activeViewTransition;
  if (vt) void vt.finished.then(later, later);
  else later();
}
