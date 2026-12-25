export type Placement =
  'bottom-start' | 'bottom-end' | 'top-start' | 'top-end' | 'bottom' | 'top' | 'right' | 'left';

export interface Rect {
  left: number;
  top: number;
  width: number;
  height: number;
}

export interface PositionResult {
  x: number;
  y: number;
  placement: Placement;
}

/**
 * JS fallback for anchor positioning (and the reference the native path is tested against): place a
 * floating box next to an anchor, flip to the opposite side when it would overflow, then shift into the viewport.
 * `rtl` mirrors *-start / *-end.
 */
export function computePosition(
  anchor: Rect,
  floating: { width: number; height: number },
  placement: Placement,
  viewport: { width: number; height: number },
  opts: { offset?: number; margin?: number; rtl?: boolean } = {},
): PositionResult {
  const { offset = 4, margin = 8, rtl = false } = opts;
  const [side, align = 'center'] = placement.split('-') as [string, string | undefined];
  // logical start/end -> physical left/right (start is the left edge in LTR, the right edge in RTL)
  const edge = align === 'center' ? 'center' : (align === 'start') !== rtl ? 'left' : 'right';
  const place = (s: string) => {
    let x = 0;
    let y = 0;
    if (s === 'bottom' || s === 'top') {
      y = s === 'bottom' ? anchor.top + anchor.height + offset : anchor.top - floating.height - offset;
      if (edge === 'center') x = anchor.left + anchor.width / 2 - floating.width / 2;
      else if (edge === 'left') x = anchor.left;
      else x = anchor.left + anchor.width - floating.width;
    } else {
      x = s === 'right' ? anchor.left + anchor.width + offset : anchor.left - floating.width - offset;
      y = anchor.top + anchor.height / 2 - floating.height / 2;
    }
    return { x, y };
  };
  const overflows = (s: string, p: { x: number; y: number }) =>
    s === 'bottom'
      ? p.y + floating.height > viewport.height - margin
      : s === 'top'
        ? p.y < margin
        : s === 'right'
          ? p.x + floating.width > viewport.width - margin
          : p.x < margin;
  const flip: Record<string, string> = { bottom: 'top', top: 'bottom', left: 'right', right: 'left' };
  let used = side;
  let pos = place(side);
  if (overflows(side, pos)) {
    const alt = place(flip[side]!);
    if (!overflows(flip[side]!, alt)) {
      used = flip[side]!;
      pos = alt;
    }
  }
  const x = Math.min(Math.max(pos.x, margin), Math.max(margin, viewport.width - floating.width - margin));
  const y = Math.min(Math.max(pos.y, margin), Math.max(margin, viewport.height - floating.height - margin));
  return { x, y, placement: (align === 'center' ? used : `${used}-${align}`) as Placement };
}
