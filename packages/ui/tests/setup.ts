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
// jsdom has no ResizeObserver (bind:clientWidth needs one): a silent stand-in, widths stay 0 and charts use their fallbacks.
if (!('ResizeObserver' in globalThis)) {
  (globalThis as unknown as { ResizeObserver: unknown }).ResizeObserver = class {
    observe() {}
    unobserve() {}
    disconnect() {}
  };
}
