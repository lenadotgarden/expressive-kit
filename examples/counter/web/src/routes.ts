import { defineRoutes, type RouteDef, screen } from '@kit/router';

const TABLE: RouteDef[] = [
  {
    name: 'home',
    path: '/',
    titleKey: 'Counters',
    level: 'top',
    icon: 'task_alt',
    section: 'home',
    load: screen(() => import('./screens/Home.svelte')),
    public: true,
  },
  {
    name: 'counter',
    path: '/counters/:id',
    titleKey: 'Counter',
    level: 'detail',
    section: 'home',
    load: screen(() => import('./screens/Detail.svelte')),
    public: true,
  },
  {
    name: 'ledger',
    path: '/ledger',
    titleKey: 'Ledger',
    level: 'top',
    icon: 'history',
    section: 'ledger',
    load: screen(() => import('./screens/Ledger.svelte')),
    public: true,
  },
];
const NOT_FOUND: RouteDef = {
  name: 'not-found',
  path: '*',
  titleKey: 'Not found',
  level: 'page',
  section: 'home',
  load: screen(() => import('./screens/NotFound.svelte')),
  public: true,
};

/** Declare the route table; returns the top level destinations. */
export const nav = defineRoutes(TABLE, NOT_FOUND);
