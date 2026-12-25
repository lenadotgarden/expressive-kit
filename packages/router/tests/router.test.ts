import { beforeEach, describe, expect, it, vi } from 'vitest';
import {
  configureRouter,
  defineRoutes,
  href,
  matchRoute,
  NAV_ROUTES,
  navigate,
  notFound,
  type RouteDef,
  router,
  routes,
  screen,
  setGuard,
  startRouter,
} from '../src';

const stub = screen(async () => ({ default: () => {} }));
const R = (
  name: string,
  path: string,
  level: RouteDef['level'],
  section: string,
  more: Partial<RouteDef> = {},
): RouteDef => ({
  name,
  path,
  titleKey: name,
  level,
  section,
  load: stub,
  ...more,
});
const TABLE: RouteDef[] = [
  R('home', '/', 'top', 'home', { public: true }),
  R('items', '/items', 'top', 'items'),
  R('item', '/items/:id', 'detail', 'items', { sameAs: 'items' }),
  R('me', '/me', 'top', 'me'),
  R('settings', '/settings', 'page', 'me', { redirect: '/me#settings' }),
  R('onboarding', '/onboarding', 'page', 'home', { public: true }),
  R('gallery', '/gallery', 'page', 'home', { dev: true }),
];
const NOT_FOUND = R('not-found', '*', 'page', 'home', { public: true });
let meTab = 'profile';

beforeEach(() => {
  defineRoutes(TABLE, NOT_FOUND);
  configureRouter({
    paneSections: ['items'],
    hashRoutes: { '/me': (h) => (meTab = h && !h.startsWith('#pair=') ? 'settings' : 'profile') },
    redirectIgnoresHash: (h) => h.startsWith('#pair='),
  });
  setGuard(null);
  meTab = 'profile';
});

describe('route table', () => {
  it('matches every documented path', () => {
    const cases: Array<[string, string, Record<string, string>?]> = [
      ['/', 'home'],
      ['/items', 'items'],
      ['/items/abc-123', 'item', { id: 'abc-123' }],
      ['/items/y%20z', 'item', { id: 'y z' }],
      ['/me', 'me'],
      ['/settings', 'settings'],
      ['/gallery', 'gallery'],
      ['/items/', 'items'],
    ];
    for (const [path, name, params] of cases) {
      const m = matchRoute(path, routes(), true);
      expect(m.route.name, path).toBe(name);
      if (params) expect(m.params).toEqual(params);
    }
  });
  it('falls back to not-found and hides dev routes in production', () => {
    expect(matchRoute('/nope', routes(), true).route).toBe(notFound());
    expect(matchRoute('/items/a/b', routes(), true).route).toBe(notFound());
    expect(matchRoute('/gallery', routes(), false).route).toBe(notFound());
  });
  it('builds urls and lists the top level destinations', () => {
    expect(href('item', { id: 'a b' })).toBe('/items/a%20b');
    expect(href('home')).toBe('/');
    expect(NAV_ROUTES.map((r) => r.name)).toEqual(['home', 'items', 'me']);
    expect(() => href('nope')).toThrow();
  });
});

describe('history router', () => {
  it('navigates, loads the screen, keeps params and handles back/forward', async () => {
    history.replaceState(null, '', '/');
    const stop = startRouter();
    await navigate('/items/abc?x=1');
    expect(location.pathname).toBe('/items/abc');
    expect(router.match.route.name).toBe('item');
    expect(router.params.id).toBe('abc');
    expect(router.query.get('x')).toBe('1');
    expect(router.direction).toBe('forward');
    expect(router.screen).toBeTruthy();
    await navigate('/me');
    history.back();
    await vi.waitFor(() => expect(router.path).toBe('/items/abc'), { timeout: 2000 });
    expect(router.direction).toBe('back');
    stop();
  });
  it('guards can redirect (onboarding gate)', async () => {
    history.replaceState(null, '', '/');
    const stop = startRouter();
    setGuard((m) => (m.route.public ? null : '/onboarding'));
    await navigate('/items');
    expect(router.match.route.name).toBe('onboarding');
    expect(location.pathname).toBe('/onboarding');
    stop();
  });
  it('a redirect route lands on its target and keeps a section fragment', async () => {
    history.replaceState(null, '', '/');
    const stop = startRouter();
    await vi.waitFor(() => expect(router.path).toBe('/'));
    await navigate('/settings');
    expect(router.match.route.name).toBe('me');
    expect(location.pathname + location.hash).toBe('/me#settings');
    expect(meTab).toBe('settings');
    await navigate('/settings#server');
    expect(location.hash).toBe('#server');
    await navigate('/', { replace: true });
    stop();
  });
  it('a pairing fragment is not taken for a section', async () => {
    history.replaceState(null, '', '/settings#pair=ABCD');
    const stop = startRouter();
    await vi.waitFor(() => expect(router.path).toBe('/me'));
    expect(location.hash).toBe('#settings');
    stop();
  });
  it('a direct load of a redirect route leaves no empty entry behind', async () => {
    history.replaceState(null, '', '/settings');
    const stop = startRouter();
    await vi.waitFor(() => expect(router.path).toBe('/me'));
    expect(location.hash).toBe('#settings');
    expect(meTab).toBe('settings');
    await navigate('/', { replace: true });
    stop();
  });
  it('intercepts same origin links but not modified clicks, externals or opt-outs', async () => {
    history.replaceState(null, '', '/');
    const stop = startRouter();
    const a = document.createElement('a');
    a.href = '/me';
    document.body.append(a);
    a.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, button: 0 }));
    await new Promise((r) => setTimeout(r, 50));
    expect(router.path).toBe('/me');
    const b = document.createElement('a');
    b.href = '/items';
    document.body.append(b);
    const ev = new MouseEvent('click', { bubbles: true, cancelable: true, button: 0, ctrlKey: true });
    b.dispatchEvent(ev);
    expect(ev.defaultPrevented).toBe(false);
    const c = document.createElement('a');
    c.href = '/items';
    c.dataset.external = '';
    document.body.append(c);
    const ev2 = new MouseEvent('click', { bubbles: true, cancelable: true, button: 0 });
    c.dispatchEvent(ev2);
    expect(ev2.defaultPrevented).toBe(false);
    stop();
  });
});

describe('history discipline', () => {
  it('moving between top level tabs replaces the entry', async () => {
    history.replaceState(null, '', '/');
    const stop = startRouter();
    await vi.waitFor(() => expect(router.path).toBe('/'));
    await navigate('/items');
    await navigate('/me');
    await navigate('/');
    const idx = (history.state as { idx: number }).idx;
    expect(location.pathname).toBe('/');
    // a page below a tab is a push, and back from it returns to the tab
    await navigate('/items');
    await navigate('/items/abc');
    expect((history.state as { idx: number }).idx).toBe(idx + 1);
    history.back();
    await vi.waitFor(() => expect(router.path).toBe('/items'), { timeout: 2000 });
    stop();
  });
  it('last tap wins: two quick taps end on the last page, not the first', async () => {
    history.replaceState(null, '', '/');
    const stop = startRouter();
    await vi.waitFor(() => expect(router.path).toBe('/'));
    const first = navigate('/items');
    const second = navigate('/me');
    await Promise.all([first, second]);
    await vi.waitFor(() => expect(router.path).toBe('/me'));
    expect(location.pathname).toBe('/me');
    stop();
  });
  it('an overlay entry is not a page: back from it leaves the router alone', async () => {
    history.replaceState(null, '', '/');
    const stop = startRouter();
    await vi.waitFor(() => expect(router.path).toBe('/'));
    await navigate('/items');
    const before = router.key;
    const { openOverlay } = await import('@kit/ui');
    let closed = false;
    openOverlay(() => {
      closed = true;
    });
    history.back();
    await vi.waitFor(() => expect(closed).toBe(true), { timeout: 2000 });
    await new Promise((r) => setTimeout(r, 50));
    expect(router.key).toBe(before);
    expect(router.path).toBe('/items');
    stop();
  });
  it('navigating while an overlay is open folds it away first', async () => {
    history.replaceState(null, '', '/');
    const stop = startRouter();
    await vi.waitFor(() => expect(router.path).toBe('/'));
    const { openOverlay } = await import('@kit/ui');
    let closed = false;
    openOverlay(() => {
      closed = true;
    });
    await navigate('/items/abc');
    expect(closed).toBe(true);
    expect(router.path).toBe('/items/abc');
    expect((history.state as { ov?: number }).ov ?? 0).toBe(0);
    history.back();
    await vi.waitFor(() => expect(router.path).toBe('/'), { timeout: 2000 });
    stop();
  });
  it('a detail page opened first gets its list underneath', async () => {
    history.replaceState(null, '', '/items/xyz');
    const stop = startRouter();
    await vi.waitFor(() => expect(router.path).toBe('/items/xyz'));
    history.back();
    await vi.waitFor(() => expect(router.path).toBe('/items'), { timeout: 2000 });
    stop();
  });
});
