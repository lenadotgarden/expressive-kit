import { afterEach, describe, expect, it, vi } from 'vitest';
import { openOverlay, overlayDepth, resetOverlaysForTest, settleOverlays } from '../src/overlay/history';

const tick = () => new Promise((r) => setTimeout(r, 30));
const ov = () => (history.state as { ov?: number } | null)?.ov ?? 0;

afterEach(async () => {
  await settleOverlays();
  resetOverlaysForTest();
});

describe('overlay history', () => {
  it('pushes one entry per overlay and closes the top one on back', async () => {
    history.replaceState({ idx: 3 }, '', '/habits');
    const closed: string[] = [];
    openOverlay(() => closed.push('a'));
    openOverlay(() => closed.push('b'));
    expect(ov()).toBe(2);
    expect(overlayDepth()).toBe(2);
    expect((history.state as { idx: number }).idx).toBe(3); // the page identity is kept
    history.back();
    await vi.waitFor(() => expect(closed).toEqual(['b']));
    expect(overlayDepth()).toBe(1);
    history.back();
    await vi.waitFor(() => expect(closed).toEqual(['b', 'a']));
    expect(ov()).toBe(0);
    expect(location.pathname).toBe('/habits');
  });

  it('releasing from the UI walks the entry back and does not call close', async () => {
    history.replaceState({ idx: 1 }, '', '/');
    const close = vi.fn();
    const release = openOverlay(close);
    expect(ov()).toBe(1);
    release();
    await vi.waitFor(() => expect(ov()).toBe(0));
    await tick();
    expect(close).not.toHaveBeenCalled();
    release(); // idempotent
    await tick();
    expect(ov()).toBe(0);
  });

  it('several releases in one tick become one traversal', async () => {
    history.replaceState({ idx: 1 }, '', '/');
    const go = vi.spyOn(history, 'go');
    const r1 = openOverlay(() => {});
    const r2 = openOverlay(() => {});
    const r3 = openOverlay(() => {});
    expect(ov()).toBe(3);
    r3();
    r2();
    r1();
    await vi.waitFor(() => expect(ov()).toBe(0));
    expect(go).toHaveBeenCalledTimes(1);
    expect(go).toHaveBeenCalledWith(-3);
    go.mockRestore();
  });

  it('closing a lower overlay first leaves a ghost that is folded away with the one above', async () => {
    history.replaceState({ idx: 1 }, '', '/');
    const closed: string[] = [];
    const lower = openOverlay(() => closed.push('lower'));
    const upper = openOverlay(() => closed.push('upper'));
    lower(); // e.g. the wizard sheet is closed by code while its step entry is still open
    expect(ov()).toBe(2);
    upper();
    await vi.waitFor(() => expect(ov()).toBe(0));
    expect(closed).toEqual([]);
  });

  it('settleOverlays closes everything and resolves once the history is back on the page entry', async () => {
    history.replaceState({ idx: 2 }, '', '/me');
    const closed: string[] = [];
    openOverlay(() => closed.push('a'));
    openOverlay(() => closed.push('b'));
    await settleOverlays();
    expect(closed).toEqual(['b', 'a']);
    expect(ov()).toBe(0);
    // a push right after is safe: nothing left to pop it
    history.pushState({ idx: 3 }, '', '/habits');
    await tick();
    expect(location.pathname).toBe('/habits');
  });

  it('an overlay opened while a walk back is in flight waits for it', async () => {
    history.replaceState({ idx: 1 }, '', '/');
    const first = openOverlay(() => {});
    first();
    const close2 = vi.fn();
    openOverlay(close2); // same tick as the release: must not be popped by the pending traversal
    await tick();
    expect(ov()).toBe(1);
    expect(overlayDepth()).toBe(1);
    expect(close2).not.toHaveBeenCalled();
  });
});
