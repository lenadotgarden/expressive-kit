import { describe, expect, it } from 'vitest';
import { shareStructure } from '../src/app-state.svelte';

describe('shareStructure', () => {
  it('returns prev itself when nothing changed', () => {
    const prev = { a: [1, { b: 2 }], c: 'x' };
    expect(shareStructure(prev, JSON.parse(JSON.stringify(prev)))).toBe(prev);
  });

  it('reuses unchanged subtrees and takes the changed ones', () => {
    const prev = {
      rows: [
        { id: 1, n: 1 },
        { id: 2, n: 2 },
      ],
      meta: { d: 'x' },
    };
    const next = {
      rows: [
        { id: 1, n: 1 },
        { id: 2, n: 3 },
      ],
      meta: { d: 'x' },
    };
    const out = shareStructure(prev, next);
    expect(out).not.toBe(prev);
    expect(out).toEqual(next);
    expect(out.rows[0]).toBe(prev.rows[0]);
    expect(out.rows[1]).not.toBe(prev.rows[1]);
    expect(out.meta).toBe(prev.meta);
  });

  it('handles added and removed keys, length changes, nulls and type changes', () => {
    expect(shareStructure({ a: 1 }, { a: 1, b: 2 })).toEqual({ a: 1, b: 2 });
    expect(shareStructure({ a: 1, b: 2 }, { a: 1 })).toEqual({ a: 1 });
    expect(shareStructure([1, 2], [1, 2, 3])).toEqual([1, 2, 3]);
    expect(shareStructure([1, 2, 3], [1, 2])).toEqual([1, 2]);
    expect(shareStructure({ a: null }, { a: { b: 1 } })).toEqual({ a: { b: 1 } });
    expect(shareStructure([], {})).toEqual({});
    expect(shareStructure({ a: undefined }, { b: undefined })).toEqual({ b: undefined });
  });
});
