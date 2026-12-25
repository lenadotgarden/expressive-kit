import type { Component } from 'svelte';

/** Where a route sits in the navigation. `top` routes are bottom bar / rail destinations (large app bar). */
export type RouteLevel = 'top' | 'detail' | 'page';

/** One screen of the app. */
export interface RouteDef {
  /** Stable id (also the nav item id for top routes). */
  name: string;
  /** Path pattern, `:param` segments. */
  path: string;
  /** Message key (or plain title) of the app bar title; the kit does not interpret it. */
  titleKey: string;
  level: RouteLevel;
  /** Icon name of the navigation item (an `@kit/ui` IconName for apps using the kit icons). */
  icon?: string;
  /** Section highlighted in the navigation for this route. */
  section: string;
  /** Lazy screen module. */
  load: () => Promise<{ default: Component<Record<string, never>> }>;
  /** Reachable without having finished onboarding (the app's guard decides what that means). */
  public?: boolean;
  /** Dev builds only. */
  dev?: boolean;
  /** Detail route that renders the same screen component as this top level route (master/detail). */
  sameAs?: string;
  /** The route has no screen of its own: it replaces itself with this path (and fragment). */
  redirect?: string;
}

/** Wrap a lazy screen import so TypeScript accepts screens that take no props. */
// biome-ignore lint/suspicious/noExplicitAny: screens take no props, the router mounts them bare
export const screen = (m: () => Promise<{ default: any }>) => m;

/** A matched route and its path parameters. */
export interface Match {
  route: RouteDef;
  params: Record<string, string>;
}

let ROUTES: readonly RouteDef[] = [];
let NOT_FOUND: RouteDef = {
  name: 'not-found',
  path: '*',
  titleKey: 'Not found',
  level: 'page',
  section: '',
  load: async () => ({ default: (() => {}) as unknown as Component<Record<string, never>> }),
  public: true,
};

/**
 * Declare the route table (static patterns before dynamic ones) and the not-found page. Call once at startup,
 * before `startRouter()`. Returns the top level destinations in navigation order.
 */
export function defineRoutes(table: readonly RouteDef[], notFound: RouteDef): readonly RouteDef[] {
  ROUTES = table;
  NOT_FOUND = notFound;
  NAV_ROUTES = table.filter((r) => r.level === 'top');
  return NAV_ROUTES;
}

/** The configured route table. */
export const routes = (): readonly RouteDef[] => ROUTES;
/** The configured not-found route. */
export const notFound = (): RouteDef => NOT_FOUND;

const compile = (path: string) => {
  const keys: string[] = [];
  const re = new RegExp(
    `^${path
      .split('/')
      .map((seg) => {
        if (seg.startsWith(':')) {
          keys.push(seg.slice(1));
          return '([^/]+)';
        }
        return seg.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
      })
      .join('/')}/?$`,
  );
  return { re, keys };
};

/** Match a pathname against a route table (dev-only routes are skipped when `dev` is false). */
export function matchRoute(
  pathname: string,
  table: readonly RouteDef[] = ROUTES,
  dev: boolean = import.meta.env.DEV,
): Match {
  const path = pathname === '' ? '/' : pathname;
  for (const route of table) {
    if (route.dev && !dev) continue;
    const { re, keys } = compile(route.path);
    const m = re.exec(path);
    if (m) {
      const params: Record<string, string> = {};
      keys.forEach((k, i) => {
        params[k] = decodeURIComponent(m[i + 1]!);
      });
      return { route, params };
    }
  }
  return { route: NOT_FOUND, params: {} };
}

/** Build a URL for a route name: `href('item', { id })`. */
export function href(name: string, params: Record<string, string> = {}): string {
  const r = ROUTES.find((x) => x.name === name);
  if (!r) throw new Error(`unknown route ${name}`);
  return r.path.replace(/:(\w+)/g, (_, k: string) => encodeURIComponent(params[k] ?? ''));
}

/** Top level destinations in navigation order (set by `defineRoutes`). */
export let NAV_ROUTES: readonly RouteDef[] = [];
