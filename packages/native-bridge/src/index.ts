/**
 * Bridge to the Tauri shell (apps/tauri). Every function is safe to call in a plain browser: it feature-detects
 * the shell and falls back to a web API, or does nothing.
 */

export type HapticKind = 'tick' | 'light' | 'confirm' | 'heavy' | 'success' | 'error';
export type NativePlatform = 'ios' | 'android' | 'macos' | 'windows' | 'linux';

export interface NativeInfo {
  platform: NativePlatform;
  version: string;
  /** The OS plays real haptics (iOS, Android). */
  haptics: boolean;
  /** A widget extension reads the published snapshot (iOS). */
  widgets: boolean;
}

/**
 * JSON the iOS widget reads from the App Group (docs/NATIVE.md, "Widget snapshot"). Keep it small. The kit only
 * knows the envelope; the app adds its own fields (a Swift decoder ignores unknown ones).
 */
export interface WidgetSnapshot {
  /** Schema version of the snapshot, so a newer app can ship fields an older widget ignores. */
  v: number;
  /** Local day, YYYY-MM-DD. */
  date: string;
  updated_at?: number;
  [field: string]: unknown;
}

interface TauriInternals {
  invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
}

const g = globalThis as typeof globalThis & { __TAURI_INTERNALS__?: Partial<TauriInternals> };

const internals = (): TauriInternals | null => {
  const t = g.__TAURI_INTERNALS__;
  return t && typeof t.invoke === 'function' ? (t as TauriInternals) : null;
};

/** True inside the Tauri shell (any platform). */
export function isNative(): boolean {
  return internals() !== null;
}

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T | undefined> {
  const t = internals();
  if (!t) return undefined;
  return (await t.invoke(cmd, args)) as T;
}

let infoCache: Promise<NativeInfo | null> | null = null;

/** Shell info (platform, version, capabilities); null in a browser. Cached. */
export function nativeInfo(): Promise<NativeInfo | null> {
  if (!isNative()) return Promise.resolve(null);
  infoCache ??= call<NativeInfo>('native_info')
    .then((i) => i ?? null)
    .catch(() => null);
  return infoCache;
}

const VIBRATE: Record<HapticKind, number | number[]> = {
  tick: 6,
  light: 12,
  confirm: [10, 30, 14],
  heavy: 40,
  success: [12, 40, 12, 40, 24],
  error: [30, 40, 30],
};

function webHaptic(kind: HapticKind): void {
  const nav = g.navigator as (Navigator & { vibrate?: (p: number | number[]) => boolean }) | undefined;
  if (nav && typeof nav.vibrate === 'function') nav.vibrate(VIBRATE[kind]);
}

/** Fire-and-forget haptic: UIKit feedback generators in the shell, `navigator.vibrate` in a browser. Never throws. */
export function haptic(kind: HapticKind): void {
  if (isNative()) {
    void call('native_haptic', { kind }).catch(() => undefined);
    return;
  }
  try {
    webHaptic(kind);
  } catch {
    /* haptics are always optional */
  }
}

/**
 * Show a notification (asks for permission when needed). Resolves true when it was shown. In a browser it uses the
 * Notification API only when permission was already granted (never prompts from here).
 */
export async function notify(title: string, body?: string): Promise<boolean> {
  try {
    if (isNative()) return (await call<boolean>('native_notify', { title, body })) === true;
    const N = (g as { Notification?: typeof Notification }).Notification;
    if (N && N.permission === 'granted') {
      new N(title, body === undefined ? undefined : { body });
      return true;
    }
  } catch {
    /* fall through */
  }
  return false;
}

/** Publish the widget snapshot (iOS widget, plugin store elsewhere). No-op in a browser. Resolves false on failure. */
export async function publishSnapshot(snapshot: WidgetSnapshot): Promise<boolean> {
  if (!isNative()) return false;
  try {
    await call('native_publish_snapshot', { snapshot });
    return true;
  } catch {
    return false;
  }
}

/** An action queued by an iOS widget button, waiting for the app (`ios/WidgetExtension/Intents.swift`). */
export interface WidgetInboxEntry {
  id: string;
  /** The app's day when the widget was drawn, YYYY-MM-DD. */
  date: string;
  /** Epoch ms of the tap. */
  at: number;
  /** The app's own fields (which item the button belonged to...). */
  [field: string]: unknown;
}

/** Take (and clear) the actions queued by widget buttons. `[]` in a browser or when there is none. */
export async function takeWidgetInbox(): Promise<WidgetInboxEntry[]> {
  if (!isNative()) return [];
  try {
    const list = await call<unknown>('native_take_widget_inbox');
    return Array.isArray(list)
      ? list.filter(
          (e): e is WidgetInboxEntry =>
            typeof e?.id === 'string' && /^\d{4}-\d{2}-\d{2}$/.test(String(e.date)),
        )
      : [];
  } catch {
    return [];
  }
}

/** One local notification to schedule (reminders). `at` is epoch milliseconds. */
export interface Reminder {
  id: number;
  at: number;
  title: string;
  body?: string;
}

export type NotificationPermission = 'granted' | 'denied' | 'prompt' | 'unsupported';

/** Current notification permission of the shell; 'unsupported' in a browser. Never prompts. */
export async function notificationPermission(): Promise<NotificationPermission> {
  if (!isNative()) return 'unsupported';
  try {
    return (await call<NotificationPermission>('native_notification_permission')) ?? 'unsupported';
  } catch {
    return 'unsupported';
  }
}

/** Ask for notification permission (the system prompt shows once); resolves with the resulting state. */
export async function requestNotificationPermission(): Promise<NotificationPermission> {
  if (!isNative()) return 'unsupported';
  try {
    return (await call<NotificationPermission>('native_request_notification_permission')) ?? 'unsupported';
  } catch {
    return 'unsupported';
  }
}

/**
 * Replace every pending local notification by `items` (iOS keeps at most 64). An empty list cancels all.
 * Resolves false in a browser or when scheduling failed.
 */
export async function scheduleReminders(items: Reminder[]): Promise<boolean> {
  if (!isNative()) return false;
  try {
    await call('native_schedule_reminders', { items: items.slice(0, 60) });
    return true;
  } catch {
    return false;
  }
}

/** Force the window's light/dark appearance (status bar, keyboard, scroll bars); 'auto' follows the system. */
export function setAppearance(mode: 'auto' | 'light' | 'dark'): void {
  if (isNative()) void call('native_set_appearance', { mode }).catch(() => undefined);
}

/** Write a line to the unified log (os_log on Apple platforms, stderr elsewhere). Fire and forget. */
export function nativeLog(level: 'debug' | 'info' | 'error', message: string): void {
  if (isNative()) void call('native_log', { level, message: message.slice(0, 2000) }).catch(() => undefined);
}

/** Autostart at login (desktop shells only). Returns the resulting state, or null when unsupported. */
export async function setAutostart(enabled: boolean): Promise<boolean | null> {
  if (!isNative()) return null;
  try {
    await call(enabled ? 'plugin:autostart|enable' : 'plugin:autostart|disable');
    return (await call<boolean>('plugin:autostart|is_enabled')) ?? null;
  } catch {
    return null; // mobile shells have no autostart plugin
  }
}

const isAppUrl = (s: unknown, scheme: string): s is string =>
  typeof s === 'string' && s.startsWith(`${scheme}://`);

/**
 * Subscribe to `<scheme>://` links (the shell dispatches a `<scheme>:deeplink` DOM event; `scheme` is the app's URL
 * scheme, default `kit`). Also delivers the URL the app was cold-started with. Returns an unsubscribe function.
 */
export function onDeepLink(cb: (url: URL) => void, scheme = 'kit'): () => void {
  const target = g as unknown as EventTarget | undefined;
  if (!target || typeof target.addEventListener !== 'function') return () => undefined;
  const handler = (e: Event) => {
    const detail = (e as CustomEvent<unknown>).detail;
    if (!isAppUrl(detail, scheme)) return;
    try {
      cb(new URL(detail));
    } catch {
      /* malformed link */
    }
  };
  target.addEventListener(`${scheme}:deeplink`, handler);
  if (isNative()) {
    void call<string | null>('native_initial_url')
      .then((u) => {
        if (isAppUrl(u, scheme)) cb(new URL(u));
      })
      .catch(() => undefined);
  }
  return () => target.removeEventListener(`${scheme}:deeplink`, handler);
}

/**
 * Route `@kit/ui` haptics to the shell. Pass `setHapticsBackend` from `@kit/ui`. Returns true when installed
 * (only on shells with real haptics; in a browser the UI keeps its own `navigator.vibrate` backend).
 */
export function installNativeBridge(opts: {
  setHapticsBackend?: (backend: ((kind: HapticKind) => void) | null) => void;
}): Promise<boolean> {
  return nativeInfo().then((info) => {
    if (info?.haptics && opts.setHapticsBackend) {
      opts.setHapticsBackend((kind) => haptic(kind));
      return true;
    }
    return false;
  });
}

/** Test seam: forget the cached shell info. */
export function _resetForTests(): void {
  infoCache = null;
}
export * from './diag';
