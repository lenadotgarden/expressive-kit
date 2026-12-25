// On-device diagnostics: a small ring buffer of what the app did (navigations, transitions, errors, long tasks,
// visibility changes), kept in memory and in localStorage so it survives a relaunch, mirrored to os_log in the native
// shell (`native_log`, subsystem of the app). an app's Diagnostics screen shows it and copies it. It never leaves the
// device on its own and never records user content: only routes, durations and error messages.
import { isNative, nativeLog } from './index';

export interface DiagEntry {
  /** Epoch ms. */
  t: number;
  /** Short kind: `nav`, `vt`, `error`, `longtask`, `vis`, `boot`, `swipe`, `sync`, `mount`. */
  k: string;
  m: string;
}

export const DIAG_CAP = 300;
const KEY = 'kit.diag';
const SAVED = 150;

let ring: DiagEntry[] = [];
let version = 0;
let saveTimer: ReturnType<typeof setTimeout> | undefined;
const listeners = new Set<() => void>();

function restore(): void {
  try {
    const raw = typeof localStorage === 'undefined' ? null : localStorage.getItem(KEY);
    const list = raw ? (JSON.parse(raw) as DiagEntry[]) : [];
    if (Array.isArray(list))
      ring = list.filter((e) => typeof e?.t === 'number' && typeof e.k === 'string').slice(-DIAG_CAP);
  } catch {
    ring = [];
  }
}
restore();

function save(): void {
  saveTimer = undefined;
  try {
    localStorage.setItem(KEY, JSON.stringify(ring.slice(-SAVED)));
  } catch {
    /* storage full or unavailable: the in-memory ring still works */
  }
}

/** Record one line. Cheap: an array push, a debounced save, one os_log line in the shell. */
export function diag(k: string, m: string): void {
  const e: DiagEntry = { t: Date.now(), k, m: m.slice(0, 300) };
  ring.push(e);
  if (ring.length > DIAG_CAP) ring.splice(0, ring.length - DIAG_CAP);
  version++;
  if (saveTimer === undefined) saveTimer = setTimeout(save, 1500);
  if (isNative()) nativeLog(k === 'error' ? 'error' : 'info', `diag ${k} ${e.m}`);
  for (const l of listeners) l();
}

export function diagEntries(): readonly DiagEntry[] {
  return ring;
}
export function diagVersion(): number {
  return version;
}
export function onDiag(fn: () => void): () => void {
  listeners.add(fn);
  return () => listeners.delete(fn);
}

export function diagClear(): void {
  ring = [];
  version++;
  save();
  for (const l of listeners) l();
}

/** Plain text for the clipboard: a header (build, platform, viewport) then one line per entry, oldest first. */
export function diagText(header: Record<string, string> = {}): string {
  const head = Object.entries({
    build: typeof __APP_VERSION__ === 'string' ? __APP_VERSION__ : '?',
    ua: typeof navigator === 'undefined' ? '?' : navigator.userAgent,
    viewport: typeof innerWidth === 'undefined' ? '?' : `${innerWidth}x${innerHeight}`,
    now: new Date().toISOString(),
    ...header,
  }).map(([k, v]) => `# ${k}: ${v}`);
  const lines = ring.map((e) => `${new Date(e.t).toISOString().slice(11, 23)} ${e.k.padEnd(8)} ${e.m}`);
  return [...head, ...lines].join('\n');
}

let installed = false;

/** Global observers: errors, rejections, long tasks, visibility. Safe to call twice. */
export function installDiagnostics(): void {
  if (installed || typeof window === 'undefined') return;
  installed = true;
  diag('boot', `start path=${location.pathname}`);
  addEventListener('error', (e) =>
    diag('error', `${e.message} @${(e.filename ?? '').split('/').pop()}:${e.lineno}`),
  );
  addEventListener('unhandledrejection', (e) => diag('error', `rejection ${String(e.reason).slice(0, 200)}`));
  document.addEventListener('visibilitychange', () => diag('vis', document.visibilityState));
  addEventListener('pageshow', (e) => diag('vis', `pageshow persisted=${e.persisted}`));
  try {
    new PerformanceObserver((list) => {
      for (const l of list.getEntries())
        if (l.duration >= 150) diag('longtask', `${Math.round(l.duration)}ms`);
    }).observe({ type: 'longtask', buffered: false });
  } catch {
    /* longtask is not available everywhere */
  }
}
