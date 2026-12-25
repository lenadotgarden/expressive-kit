// jsdom lacks these; components feature-detect them but tests need stable stubs.
if (!globalThis.matchMedia) {
  globalThis.matchMedia = ((q: string) => ({
    matches: false,
    media: q,
    addEventListener() {},
    removeEventListener() {},
    addListener() {},
    removeListener() {},
    onchange: null,
    dispatchEvent: () => false,
  })) as unknown as typeof matchMedia;
}
if (!('animate' in Element.prototype)) {
  (Element.prototype as unknown as { animate: unknown }).animate = () => {
    const a = {
      cancel() {},
      finish() {},
      finished: Promise.resolve(),
      onfinish: null as null | (() => void),
    };
    return a;
  };
}
// layout.svelte.ts reads these on start; jsdom has no IntersectionObserver/ResizeObserver either.
class NoopObserver {
  observe() {}
  unobserve() {}
  disconnect() {}
}
(globalThis as Record<string, unknown>).ResizeObserver ??= NoopObserver;
(globalThis as Record<string, unknown>).IntersectionObserver ??= NoopObserver;
