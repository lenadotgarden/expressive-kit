import type { Action } from 'svelte/action';
import { motion } from '../motion/settings.svelte';
import { computePosition } from './floating';

export interface TooltipOptions {
  text: string;
  /** ms before showing on hover (keyboard focus shows immediately). */
  delay?: number;
  /** Touch: show the label after pressing and holding this long (ms). 0 disables. Default 520. */
  holdMs?: number;
}

let seq = 0;

/** Plain tooltip: hover (after a delay) or keyboard focus; Escape dismisses; wired with aria-describedby. */
export const tooltip: Action<HTMLElement, TooltipOptions | string> = (node, options) => {
  const get = (o: TooltipOptions | string): TooltipOptions => (typeof o === 'string' ? { text: o } : o);
  let o = get(options);
  let tip: HTMLElement | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const id = `kit-tip-${++seq}`;

  const show = () => {
    if (tip || !o.text) return;
    tip = document.createElement('div');
    tip.id = id;
    tip.className = 'kit-tooltip';
    tip.setAttribute('role', 'tooltip');
    tip.textContent = o.text;
    document.body.append(tip);
    node.setAttribute('aria-describedby', id);
    const a = node.getBoundingClientRect();
    const f = tip.getBoundingClientRect();
    const { x, y } = computePosition(
      a,
      f,
      'top',
      { width: innerWidth, height: innerHeight },
      { offset: 8, rtl: getComputedStyle(node).direction === 'rtl' },
    );
    tip.style.left = `${x}px`;
    tip.style.top = `${y}px`;
    if (!motion.reduced) {
      tip.animate?.(
        [
          { opacity: 0, scale: 0.85 },
          { opacity: 1, scale: 1 },
        ],
        { duration: Math.min(200, motion.linear('fastEffects').durationMs + 60), easing: 'ease-out' },
      );
    }
  };
  const hide = () => {
    clearTimeout(timer);
    clearTimeout(hideTimer);
    tip?.remove();
    tip = null;
    node.removeAttribute('aria-describedby');
  };
  const enter = (e: PointerEvent) => {
    if (e.pointerType === 'touch') return;
    clearTimeout(timer);
    timer = setTimeout(show, o.delay ?? 450);
  };
  // touch has no hover: press and hold shows the label for a moment (the click that follows is swallowed)
  let holdTimer: ReturnType<typeof setTimeout> | undefined;
  let hideTimer: ReturnType<typeof setTimeout> | undefined;
  let held = false;
  const down = (e: PointerEvent) => {
    hide();
    if (e.pointerType !== 'touch' || o.holdMs === 0) return;
    clearTimeout(holdTimer);
    held = false;
    holdTimer = setTimeout(() => {
      held = true;
      show();
      hideTimer = setTimeout(hide, 1800);
    }, o.holdMs ?? 520);
  };
  const cancelHold = () => clearTimeout(holdTimer);
  const swallow = (e: Event) => {
    if (held) {
      held = false;
      e.preventDefault();
      e.stopImmediatePropagation();
    }
  };
  const focus = () => {
    if (node.matches(':focus-visible')) show();
  };
  const esc = (e: KeyboardEvent) => e.key === 'Escape' && hide();
  node.addEventListener('pointerenter', enter);
  node.addEventListener('pointerleave', hide);
  node.addEventListener('pointerdown', down);
  node.addEventListener('pointerup', cancelHold);
  node.addEventListener('pointercancel', cancelHold);
  node.addEventListener('click', swallow, true);
  node.addEventListener('focus', focus);
  node.addEventListener('blur', hide);
  node.addEventListener('keydown', esc);
  return {
    update(next) {
      o = get(next);
      if (tip) tip.textContent = o.text;
    },
    destroy() {
      hide();
      node.removeEventListener('pointerenter', enter);
      node.removeEventListener('pointerleave', hide);
      node.removeEventListener('pointerdown', down);
      node.removeEventListener('pointerup', cancelHold);
      node.removeEventListener('pointercancel', cancelHold);
      node.removeEventListener('click', swallow, true);
      clearTimeout(holdTimer);
      node.removeEventListener('focus', focus);
      node.removeEventListener('blur', hide);
      node.removeEventListener('keydown', esc);
    },
  };
};
