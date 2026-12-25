import { settleOverlays, viewTransition } from '@kit/ui';
import { type Component, tick } from 'svelte';
import { type Match, matchRoute, NAV_ROUTES } from './routes';

/**
 * What an app tells the router. Everything domain-specific lives here, the algorithm (history entries, overlay
 * entries, last-tap-wins, View Transition naming, keep-alive pool, scroll restore) is the kit's.
 */
export interface RouterConfig {
  /** Sections whose list and detail share an element (container transform) or sit side by side in panes. */
  paneSections?: readonly string[];
  /**
   * Optional override of the transition plan for a move inside a pane section (two-pane layouts). Return
   * `undefined` to use the default (shared element between list and detail, else axis).
   */
  paneMotion?: (from: Match, to: Match) => { motion: 'pane'; keepScroll: boolean } | undefined;
  /**
   * An avatar-like element that morphs between its tile and the detail hero: the id of the entity a move between
   * these routes carries. The element carries `data-vt-avatar="<id>"` inside the visible screen.
   */
  avatarOf?: (from: Match, to: Match) => string | undefined;
  /** Routes that are one page with sections chosen by the fragment (settings tabs): pathname -> apply(hash). */
  hashRoutes?: Record<string, (hash: string) => void>;
  /** A fragment that does NOT name a section (a one-time pairing link): a redirect uses the route's own fragment instead. */
  redirectIgnoresHash?: (hash: string) => boolean;
  /** Log navigation steps (the app's diagnostics ring). */
  diag?: (kind: string, message: string) => void;
}

let config: RouterConfig = {};
/** Configure the router once at startup, before `startRouter()`. */
export function configureRouter(c: RouterConfig): void {
  config = c;
}
const diag = (k: string, m: string): void => config.diag?.(k, m);

export type Direction = 'forward' | 'back' | 'none';
/**
 * What kind of move this is, for the transition design (Material 3 Expressive):
 * - `shared`: list <-> detail on one section (container transform of the card into the hero, and back)
 * - `axis`: hierarchical move without a shared element (shared axis X, forward/back)
 * - `peer`: top level destination to top level destination (fade through)
 * - `pane`: master/detail with both panes on screen: only the detail pane swaps, nothing else moves
 */
export type Motion = 'shared' | 'axis' | 'peer' | 'pane' | 'none';

interface HistState {
  idx: number;
  /** Scroll offset of this entry, kept up to date while the user scrolls (restored on back/forward and reload). */
  y?: number;
  /** Number of overlays (sheets, dialogs, wizard steps) open on top of this page: see `@kit/ui` overlay history. */
  ov?: number;
}

/** A top level screen that stays mounted (keep-alive) once visited. */
export interface PooledScreen {
  /** Name of the top level route. */
  name: string;
  component: Component;
}

class RouterState {
  path = $state('/');
  search = $state('');
  match = $state.raw<Match>(matchRoute('/'));
  direction = $state<Direction>('none');
  motion = $state<Motion>('none');
  /** The loaded screen component of the current route. */
  screen = $state.raw<Component | null>(null);
  /**
   * Top level screens already visited: they stay mounted (hidden) so a tab switch keeps their state, their data
   * and their scroll, and nothing is fetched or rebuilt again.
   */
  pool = $state.raw<PooledScreen[]>([]);
  /** Name of the pooled screen that is on show, or null when a page outside the pool is. */
  poolActive = $state<string | null>(null);
  /** A screen may override the app bar title (detail pages show the entity name). */
  titleOverride = $state<string | null>(null);
  /** Bumps on every navigation, used to key the screen so it re-mounts. */
  key = $state(0);
  /**
   * Keys the mounted screen. Unlike `key` it stays the same for a master/detail swap, so the list (its sort, filters
   * and scroll) is not re-created when another item opens.
   */
  screenKey = $state(0);
  get params(): Record<string, string> {
    return this.match.params;
  }
  get query(): URLSearchParams {
    return new URLSearchParams(this.search);
  }
}

export const router = new RouterState();

/** Scroll offset of each pooled tab, kept while another tab is on show. */
const tabScroll = new Map<string, number>();

/**
 * The page change that was asked for last and has not committed yet. A View Transition commits a frame or more after the
 * tap (the old page is captured first, a lazy screen may still load), and `router.path` only moves at the commit: a
 * second tap in that window must be compared with where the app is HEADING, not with the page still on show, or
 * tapping the page you just left is taken for "already there" and dropped (the app then ends on the first tap's page).
 */
let pending: { id: number; path: string; search: string } | null = null;
let navSeq = 0;
const aimed = (): { path: string; search: string } => pending ?? { path: router.path, search: router.search };

let idx = 0;
/** Navigations overlap while a lazy screen loads: only the newest one may commit. */
let seq = 0;
let guard: ((m: Match) => string | null) | null = null;
let started = false;

/** A guard may redirect: return a path to go there instead (e.g. onboarding gate), or null. */
export function setGuard(fn: ((m: Match) => string | null) | null): void {
  guard = fn;
}

// ---------------------------------------------------------------------------------------------
// Scroll: reset on every new page, restore only on back/forward (and reload).
// ---------------------------------------------------------------------------------------------

let saveTimer: ReturnType<typeof setTimeout> | undefined;
const writeScroll = () => {
  clearTimeout(saveTimer);
  saveTimer = undefined;
  try {
    history.replaceState(
      { ...(history.state as HistState | null), idx, y: Math.round(scrollY) } satisfies HistState,
      '',
    );
  } catch {
    /* replaceState is rate limited in some browsers: a lost sample only costs a scroll position */
  }
};
const onScroll = () => {
  clearTimeout(saveTimer);
  saveTimer = setTimeout(writeScroll, 120);
};

/**
 * Scroll to `y`. Live queries fill screens in after the first paint, so the target may not exist yet: keep trying
 * for 800 ms, but never hold the View Transition (the page is frozen meanwhile) for more than 120 ms.
 */
async function placeScroll(y: number): Promise<void> {
  await tick();
  scrollTo(0, y);
  if (y === 0) return;
  const t0 = performance.now();
  let release: () => void = () => {};
  const held = new Promise<void>((r) => {
    release = r;
  });
  const step = () => {
    scrollTo(0, y);
    const dt = performance.now() - t0;
    if (dt > 120) release();
    if (Math.abs(scrollY - y) < 2 || dt > 800) return release();
    requestAnimationFrame(step);
  };
  requestAnimationFrame(step);
  await held;
}

// ---------------------------------------------------------------------------------------------
// Transition planning
// ---------------------------------------------------------------------------------------------

const SHARED = 'vt-shared';
const AVATAR = 'vt-avatar-';

interface Plan {
  motion: Motion;
  /** Id shared between the list card (`data-vt-id`) and the detail hero (`data-vt-hero`). */
  shared?: string;
  /** Keep the scroll position (master/detail swap with the list still on screen). */
  keepScroll: boolean;
}

function plan(from: Match, to: Match): Plan {
  const a = from.route;
  const b = to.route;
  if (a.name === b.name && JSON.stringify(from.params) === JSON.stringify(to.params))
    return { motion: 'none', keepScroll: true };
  const sameSection = a.section === b.section && (config.paneSections ?? []).includes(a.section);
  const hier = (x: typeof a) => x.level === 'top' || x.level === 'detail';
  if (sameSection && hier(a) && hier(b)) {
    const pane = config.paneMotion?.(from, to);
    if (pane) return pane;
    if (a.level === 'top' && b.level === 'detail' && to.params.id)
      return { motion: 'shared', shared: to.params.id, keepScroll: false };
    if (a.level === 'detail' && b.level === 'top' && from.params.id)
      return { motion: 'shared', shared: from.params.id, keepScroll: false };
  }
  if (a.level === 'top' && b.level === 'top') return { motion: 'peer', keepScroll: false };
  return { motion: 'axis', keepScroll: false };
}

const byId = (attr: 'data-vt-id' | 'data-vt-hero', id: string): HTMLElement | null =>
  document.querySelector<HTMLElement>(
    attr === 'data-vt-hero' ? '[data-vt-hero]' : `[data-vt-id="${CSS.escape(id)}"]`,
  );

/** Name the element that leaves (old snapshot). Returns false when it is not on screen (then fall back to `axis`). */
function nameOld(p: Plan, forward: boolean): boolean {
  if (p.motion !== 'shared' || !p.shared) return false;
  const el = forward ? byId('data-vt-id', p.shared) : byId('data-vt-hero', p.shared);
  if (!el) return false;
  // keep the card inside the viewport: a card scrolled out of view would fly in from nowhere
  const r = el.getBoundingClientRect();
  if (r.bottom < 0 || r.top > innerHeight) return false;
  el.style.viewTransitionName = SHARED;
  return true;
}

/**
 * The avatar morphs between its tile and the detail hero. Only the avatar being opened carries a
 * `view-transition-name`, and only while the transition runs: with a permanent name on every tile each page change
 * captured one extra group per entity (57 tiles = 57 snapshots and animations on every tab switch).
 * `old`: the page that is leaving (must be in the viewport, else the avatar would fly in from nowhere).
 */
function nameAvatar(id: string, old: boolean): boolean {
  const av = document.querySelector<HTMLElement>(
    `main .screen:not([hidden]) [data-vt-avatar="${CSS.escape(id)}"]`,
  );
  if (!av) return false;
  if (old) {
    const r = av.getBoundingClientRect();
    if (r.bottom < 0 || r.top > innerHeight) return false;
  }
  av.style.viewTransitionName = `${AVATAR}${id}`;
  return true;
}
/** Name the element that arrives (new snapshot), after the new screen is mounted. */
function nameNew(p: Plan, forward: boolean): void {
  if (!p.shared) return;
  const el = forward ? byId('data-vt-hero', p.shared) : byId('data-vt-id', p.shared);
  if (el) el.style.viewTransitionName = SHARED;
}
function clearNames(): void {
  for (const el of document.querySelectorAll<HTMLElement>('[style*="view-transition-name"]')) {
    const n = el.style.viewTransitionName;
    if (n === SHARED || n.startsWith(AVATAR)) el.style.viewTransitionName = '';
  }
}

interface CommitOpts {
  /** Id of the page change this commit belongs to (see `pending`). */
  navId?: number;
  direction: Direction;
  plan: Plan;
  /** Scroll offset to restore (back/forward), otherwise the new page starts at the top. */
  restoreY?: number;
  /** Name the arriving shared element inside the transition callback. */
  nameArrival?: boolean;
  /** Entity whose avatar morphs (named on arrival, as the old one was named before the transition). */
  avatar?: string;
}

/** Routes that only redirect (`/settings` -> `/me#settings`): the target path and fragment, keeping a fragment that names a section. */
function redirectOf(pathname: string, hash: string): string | null {
  const r = matchRoute(pathname).route.redirect;
  if (!r) return null;
  const [p, h = ''] = r.split('#');
  const keep = hash && (config.redirectIgnoresHash ? !config.redirectIgnoresHash(hash) : true);
  return `${p}#${keep ? hash.slice(1) : h}`;
}

async function commit(path: string, search: string, o: CommitOpts): Promise<void> {
  try {
    await commitOnce(path, search, o);
  } finally {
    if (pending && pending.id === o.navId) pending = null;
  }
}

async function commitOnce(path: string, search: string, o: CommitOpts): Promise<void> {
  const mine = ++seq;
  const red = redirectOf(path, location.hash);
  if (red) {
    history.replaceState({ idx } satisfies HistState, '', red);
    path = red.split('#')[0]!;
    search = '';
  }
  let match = matchRoute(path);
  config.hashRoutes?.[match.route.path]?.(location.hash);
  const redirect = guard?.(match);
  if (redirect && redirect !== path) {
    history.replaceState({ idx } satisfies HistState, '', redirect);
    match = matchRoute(redirect);
    path = redirect;
    search = '';
  }
  // Load the screen first so a View Transition snapshots the finished page, not a blank.
  const t0 = performance.now();
  const mod = await match.route.load();
  if (mine !== seq) {
    diag('nav', `#${mine} ${path} superseded by #${seq}`);
    return; // superseded by a newer navigation
  }
  router.direction = o.direction;
  router.motion = o.plan.motion;
  router.path = path;
  router.search = search;
  router.match = match;
  const component = mod.default as Component;
  // Top level screens (and the detail route that shares their component) are pooled, everything else is mounted
  // fresh under a key.
  const poolName = match.route.level === 'top' ? match.route.name : (match.route.sameAs ?? null);
  const leaving = router.poolActive;
  if (leaving) tabScroll.set(leaving, scrollY);
  const revisit = poolName !== null && poolName !== leaving && router.pool.some((p) => p.name === poolName);
  if (poolName && !router.pool.some((p) => p.name === poolName)) {
    router.pool = [...router.pool, { name: poolName, component }];
  }
  router.poolActive = poolName;
  router.screen = component;
  router.titleOverride = null;
  router.key++;
  if (o.plan.motion !== 'pane' && !poolName) router.screenKey++;
  await tick();
  // A tab that comes back from another tab is where it was left; a first visit and a page start at the top.
  const tabY =
    revisit && match.route.level === 'top' && o.restoreY == null ? (tabScroll.get(poolName) ?? 0) : undefined;
  if (tabY != null) await placeScroll(tabY);
  else if (!o.plan.keepScroll) await placeScroll(o.restoreY ?? 0);
  else if (o.restoreY != null) await placeScroll(o.restoreY);
  if (o.nameArrival) nameNew(o.plan, o.direction === 'forward');
  if (o.avatar) nameAvatar(o.avatar, false);
  diag(
    'nav',
    `#${mine} ${path} shown ${Math.round(performance.now() - t0)}ms ${o.plan.motion}${mine !== seq ? ' (newer pending)' : ''}`,
  );
}

async function go(
  path: string,
  search: string,
  direction: Direction,
  restoreY?: number,
  instant = false,
): Promise<void> {
  const target = matchRoute(path);
  const navId = ++navSeq;
  pending = { id: navId, path, search };
  if (instant) {
    // The system already animated this move (back gesture): a second transition on top would double it.
    await commit(path, search, { navId, direction, plan: { motion: 'none', keepScroll: false }, restoreY });
    return;
  }
  let p = plan(router.match, target);
  const forward = direction !== 'back';
  const named = nameOld(p, forward);
  const avatarId = config.avatarOf?.(router.match, target);
  const avatar = avatarId && nameAvatar(avatarId, true) ? avatarId : undefined;
  if (p.motion === 'shared' && !named) p = { ...p, motion: 'axis', shared: undefined };
  // Types drive the CSS (`html:active-view-transition-type(shared)`), direction picks the sense of the slide.
  const types = [p.motion, direction === 'none' ? 'forward' : direction];
  const started = performance.now();
  await viewTransition(
    () => commit(path, search, { navId, direction, plan: p, restoreY, nameArrival: named, avatar }),
    {
      types,
      onfinished: () => {
        clearNames();
        diag('vt', `${types.join('+')} ${path} finished ${Math.round(performance.now() - started)}ms`);
      },
    },
  );
}

/** Go to a path. `replace` swaps the history entry. Runs inside a View Transition when supported. */
export async function navigate(to: string, opts: { replace?: boolean } = {}): Promise<void> {
  let url = new URL(to, location.origin);
  if (url.origin !== location.origin) {
    location.href = to;
    return;
  }
  const red = redirectOf(url.pathname, url.hash);
  if (red) url = new URL(red, location.origin);
  // Same page, another section of a fragment page (a settings tab): no navigation, only the section and the address change.
  const heading = aimed();
  const onHash = config.hashRoutes?.[url.pathname];
  if (onHash && url.pathname === heading.path && url.search === heading.search) {
    onHash(url.hash);
    history.replaceState(history.state, '', url.pathname + url.search + url.hash);
    return;
  }
  // Sheets and dialogs own history entries: close them (and let the history settle) before this page change,
  // otherwise their pending traversal would pop the entry pushed below.
  await settleOverlays();
  if (url.pathname === aimed().path && url.search === aimed().search && !opts.replace) {
    diag('nav', `${url.pathname} ignored: already ${pending ? 'heading there' : 'there'}`);
    return;
  }
  const target = matchRoute(url.pathname);
  // Bottom bar / rail: moving between top level destinations replaces the entry, so back never walks through
  // every tab that was visited.
  const tabSwitch = !opts.replace && router.match.route.level === 'top' && target.route.level === 'top';
  const replace = opts.replace || tabSwitch;
  const next = url.pathname + url.search + url.hash;
  writeScroll(); // remember where this entry was left
  if (replace) history.replaceState({ idx, y: 0 } satisfies HistState, '', next);
  else history.pushState({ idx: ++idx, y: 0 } satisfies HistState, '', next);
  const direction: Direction = opts.replace ? 'none' : 'forward';
  await go(url.pathname, url.search, direction);
}

/** Set while the app's own back button runs, so `popstate` can tell it from a system gesture. */
let ownBack = false;

/**
 * One step back in the app. Without an earlier entry of this app (deep link, fresh PWA launch), go to `fallback`
 * (replacing the entry) instead of leaving.
 */
export function back(fallback = '/'): void {
  if (idx > 0) {
    ownBack = true;
    history.back();
  } else void navigate(fallback, { replace: true });
}

/** Set while the edge swipe back runs: the page has already slid away, so the router must not animate again. */
let instantBack = false;

/**
 * Back after the app's own edge swipe (see `lib/swipe-back.ts`): same move as `back()`, without a transition of
 * its own. Resolves once the previous page is mounted.
 */
export async function swipeBack(fallback = parentPath()): Promise<void> {
  if (idx > 0) {
    instantBack = true;
    const done = new Promise<void>((resolve) => {
      const on = () => {
        removeEventListener('popstate', on);
        // the router's own popstate handler ran first (it was registered earlier): wait for its commit to land
        setTimeout(resolve, 0);
      };
      addEventListener('popstate', on);
    });
    history.back();
    await done;
    await new Promise((r) => requestAnimationFrame(() => r(null)));
  } else await navigate(fallback, { replace: true });
}

/** The list a detail page belongs to (`/items/:id` -> `/items`), else the root. */
export function parentPath(m: Match = router.match): string {
  return NAV_ROUTES.find((r) => r.section === m.route.section)?.path ?? '/';
}

// ---------------------------------------------------------------------------------------------
// Prefetch: the chunk of a screen is fetched before it is asked for (idle time, hover, touch, focus).
// `import()` dedupes, so a prefetch that is still in flight is simply awaited by the navigation.
// ---------------------------------------------------------------------------------------------

const prefetched = new Set<string>();
/** Fetch the code of the screen behind `path` (no-op when already asked for or when the network is saving data). */
export function prefetch(path: string): void {
  const conn = (navigator as Navigator & { connection?: { saveData?: boolean } }).connection;
  if (conn?.saveData) return;
  const { route } = matchRoute(path);
  if (prefetched.has(route.name)) return;
  prefetched.add(route.name);
  route.load().catch(() => prefetched.delete(route.name));
}

/** Warm every top level screen once the first one is on screen, then follow the pointer. Returns a disposer. */
function startPrefetch(): () => void {
  const idle: (cb: () => void) => void =
    'requestIdleCallback' in window
      ? (cb) => requestIdleCallback(cb, { timeout: 4000 })
      : (cb) => setTimeout(cb, 1500);
  idle(() => {
    for (const r of NAV_ROUTES) prefetch(r.path);
  });
  const hint = (e: Event) => {
    const a = (e.target as Element | null)?.closest?.('a[href]') as HTMLAnchorElement | null;
    if (!a || a.target || a.origin !== location.origin) return;
    prefetch(a.pathname);
  };
  const opts = { passive: true, capture: true } as const;
  document.addEventListener('pointerover', hint, opts);
  document.addEventListener('touchstart', hint, opts);
  document.addEventListener('focusin', hint, opts);
  return () => {
    document.removeEventListener('pointerover', hint, opts);
    document.removeEventListener('touchstart', hint, opts);
    document.removeEventListener('focusin', hint, opts);
  };
}

/** Start listening: initial route, back/forward buttons, and same-origin link clicks. Returns a disposer. */
export function startRouter(): () => void {
  if (started) return () => {};
  started = true;
  const initial = history.state as HistState | null;
  idx = initial?.idx ?? 0;
  history.replaceState({ idx, y: initial?.y ?? 0 } satisfies HistState, '');
  if (initial?.ov) {
    // Reloaded with an overlay entry on top: the overlay is gone, drop its entries so back is not a dead press.
    history.go(-initial.ov);
  } else if (idx === 0 && !initial) {
    // Opened straight on a detail page (shortcut, shared link, PWA launch): put its list underneath so back
    // goes there rather than leaving the app.
    const m = matchRoute(location.pathname);
    if (m.route.level === 'detail') {
      const up = parentPath(m);
      const here = location.pathname + location.search + location.hash;
      history.replaceState({ idx: 0, y: 0 } satisfies HistState, '', up);
      history.pushState({ idx: ++idx, y: 0 } satisfies HistState, '', here);
    }
  }
  // We own scroll restoration (the browser would restore before the lazy screen exists).
  if ('scrollRestoration' in history) history.scrollRestoration = 'manual';
  addEventListener('scroll', onScroll, { passive: true });
  const first = commit(location.pathname, location.search, {
    direction: 'none',
    plan: { motion: 'none', keepScroll: false },
    restoreY: initial?.y ?? 0,
  });

  const onPop = (e: PopStateEvent) => {
    clearTimeout(saveTimer);
    const st = e.state as HistState | null;
    const next = st?.idx ?? 0;
    const viaButton = ownBack;
    ownBack = false;
    // Same page, only an overlay entry (or the fragment) changed: the overlay history closes it, not the router.
    if (next === idx && location.pathname === aimed().path && location.search === aimed().search) return;
    const direction: Direction = next < idx ? 'back' : 'forward';
    idx = next;
    // A system back gesture (touch) is already animated by the OS: no second transition on top of it.
    const gesture = instantBack || (!viaButton && matchMedia('(pointer: coarse)').matches);
    instantBack = false;
    void go(location.pathname, location.search, direction, st?.y ?? 0, gesture);
  };
  const onClick = (e: MouseEvent) => {
    if (e.defaultPrevented || e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
    const a = (e.target as Element | null)?.closest?.('a[href]') as HTMLAnchorElement | null;
    if (!a || a.target || a.hasAttribute('download') || a.dataset.external !== undefined) return;
    const url = new URL(a.href, location.href);
    if (url.origin !== location.origin) return;
    e.preventDefault();
    void navigate(url.pathname + url.search + url.hash);
  };
  addEventListener('popstate', onPop);
  document.addEventListener('click', onClick);
  const stopPrefetch = startPrefetch();
  void first;
  return () => {
    stopPrefetch();
    removeEventListener('popstate', onPop);
    removeEventListener('scroll', onScroll);
    document.removeEventListener('click', onClick);
    started = false;
  };
}
