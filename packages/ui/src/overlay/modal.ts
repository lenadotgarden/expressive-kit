import { motion } from '../motion/settings.svelte';

/** Show a native <dialog> (modal by default). Safe to call when already open. */
export function showDialog(el: HTMLDialogElement, modal = true): void {
  if (el.open) return;
  if (modal) el.showModal();
  else el.show();
}

/** Run an exit animation (if any), then close the dialog. */
export async function hideDialog(el: HTMLDialogElement, exit?: () => Animation | null): Promise<void> {
  if (!el.open) return;
  const a = motion.reduced ? null : exit?.();
  if (a) await a.finished.catch(() => {});
  if (el.open) el.close();
}

/** Fade the ::backdrop (Chrome/Safari support the pseudoElement option; elsewhere it just appears). */
export function fadeBackdrop(el: HTMLElement, from: number, to: number, duration = 200): Animation | null {
  if (motion.reduced) return null;
  try {
    return (
      el.animate?.([{ opacity: from }, { opacity: to }], {
        duration,
        easing: 'ease-out',
        fill: 'both',
        pseudoElement: '::backdrop',
      }) ?? null
    );
  } catch {
    return null;
  }
}
