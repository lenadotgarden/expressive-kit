// @kit/router public API: history router with overlay entries, last-tap-wins navigation, View Transition
// planning/naming, a keep-alive tab pool and the edge swipe back.
export { default as KeepAlive } from './KeepAlive.svelte';
export {
  back,
  configureRouter,
  type Direction,
  type Motion,
  navigate,
  type PooledScreen,
  parentPath,
  prefetch,
  type RouterConfig,
  router,
  setGuard,
  startRouter,
  swipeBack,
} from './router.svelte';
export {
  defineRoutes,
  href,
  type Match,
  matchRoute,
  NAV_ROUTES,
  notFound,
  type RouteDef,
  type RouteLevel,
  routes,
  screen,
} from './routes';
export { screenActive, setScreenActive } from './screen-active';
export { canStart, commits, startSwipeBack, type SwipeEnv } from './swipe-back';
