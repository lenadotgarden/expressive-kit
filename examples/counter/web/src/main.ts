performance.mark('counter:main');

import { initMotion, initTheme } from '@kit/ui';
import '@kit/ui/styles.css';
import { mount } from 'svelte';
import App from './App.svelte';

// Order matters: ui singletons first (they read their own persisted state).
initTheme();
initMotion();
mount(App, { target: document.getElementById('app')! });
