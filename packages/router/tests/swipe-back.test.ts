import { describe, expect, it } from 'vitest';
import { commits } from '../src/swipe-back';

describe('edge swipe back: when a release commits', () => {
  it('commits past a third of the width', () => {
    expect(commits(140, 400, 0)).toBe(true);
    expect(commits(100, 400, 0)).toBe(false);
  });
  it('commits on a fling whatever the distance', () => {
    expect(commits(40, 400, 0.6)).toBe(true);
    expect(commits(40, 400, 0.2)).toBe(false);
  });
  it('never commits a swipe that ends left of where it started', () => {
    expect(commits(-10, 400, 2)).toBe(false);
    expect(commits(0, 400, 2)).toBe(false);
  });
});
