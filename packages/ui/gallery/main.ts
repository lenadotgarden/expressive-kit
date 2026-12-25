import { mount } from 'svelte';
import '../src/styles/index.css';
import { initMotion } from '../src/motion/settings.svelte';
import { initTheme } from '../src/tokens/theme.svelte';
import './gallery.css';
import App from './App.svelte';

initTheme();
initMotion();
mount(App, { target: document.getElementById('app')! });
