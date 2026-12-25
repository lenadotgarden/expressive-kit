import type { Component } from 'svelte';
import type { IconName } from '../src';
import type { PageId } from './page-ids';

export interface PageDef {
  id: PageId;
  title: string;
  icon: IconName;
  load: () => Promise<{ default: Component }>;
}

export const PAGES: PageDef[] = [
  {
    id: 'foundations',
    title: 'Foundations',
    icon: 'palette',
    load: () => import('./pages/Foundations.svelte'),
  },
  { id: 'buttons', title: 'Buttons', icon: 'touch_app', load: () => import('./pages/Buttons.svelte') },
  { id: 'actions', title: 'Actions', icon: 'bolt', load: () => import('./pages/Actions.svelte') },
  { id: 'selection', title: 'Selection', icon: 'task_alt', load: () => import('./pages/Selection.svelte') },
  { id: 'inputs', title: 'Inputs', icon: 'edit_calendar', load: () => import('./pages/Inputs.svelte') },
  { id: 'navigation', title: 'Navigation', icon: 'menu', load: () => import('./pages/Navigation.svelte') },
  {
    id: 'containment',
    title: 'Containers',
    icon: 'grid_view',
    load: () => import('./pages/Containment.svelte'),
  },
  { id: 'overlays', title: 'Overlays', icon: 'open_in_new', load: () => import('./pages/Overlays.svelte') },
  { id: 'progress', title: 'Progress', icon: 'hourglass_top', load: () => import('./pages/Progress.svelte') },
  { id: 'insights', title: 'Insights', icon: 'bar_chart', load: () => import('./pages/Insights.svelte') },
];
