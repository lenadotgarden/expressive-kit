import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  _resetForTests,
  haptic,
  installNativeBridge,
  isNative,
  nativeInfo,
  notify,
  onDeepLink,
  publishSnapshot,
  setAutostart,
} from '../src/index.ts';

type G = typeof globalThis & Record<string, unknown>;
const g = globalThis as G;

function stubShell(handler: (cmd: string, args?: Record<string, unknown>) => unknown) {
  const invoke = vi.fn(async (cmd: string, args?: Record<string, unknown>) => handler(cmd, args));
  g.__TAURI_INTERNALS__ = { invoke };
  return invoke;
}

beforeEach(() => {
  _resetForTests();
});
afterEach(() => {
  delete g.__TAURI_INTERNALS__;
  vi.unstubAllGlobals();
});

describe('feature detection', () => {
  it('is false in a browser and true with the Tauri internals', () => {
    expect(isNative()).toBe(false);
    stubShell(() => undefined);
    expect(isNative()).toBe(true);
  });

  it('ignores a bogus internals object', () => {
    g.__TAURI_INTERNALS__ = {};
    expect(isNative()).toBe(false);
  });

  it('nativeInfo is null in a browser and cached in the shell', async () => {
    expect(await nativeInfo()).toBeNull();
    const info = { platform: 'ios', version: '0.1.0', haptics: true, widgets: true };
    const invoke = stubShell(() => info);
    expect(await nativeInfo()).toEqual(info);
    await nativeInfo();
    expect(invoke).toHaveBeenCalledTimes(1);
  });
});

describe('haptic', () => {
  it('uses navigator.vibrate in a browser', () => {
    const vibrate = vi.fn(() => true);
    vi.stubGlobal('navigator', { vibrate });
    haptic('success');
    expect(vibrate).toHaveBeenCalledWith([12, 40, 12, 40, 24]);
  });

  it('does not throw without vibrate support', () => {
    vi.stubGlobal('navigator', {});
    expect(() => haptic('tick')).not.toThrow();
  });

  it('invokes the shell command and never throws when it rejects', async () => {
    const invoke = stubShell(() => {
      throw new Error('boom');
    });
    expect(() => haptic('heavy')).not.toThrow();
    expect(invoke).toHaveBeenCalledWith('native_haptic', { kind: 'heavy' });
    await Promise.resolve();
  });
});

describe('notify', () => {
  it('goes through the shell', async () => {
    const invoke = stubShell(() => true);
    expect(await notify('Kit', 'Time to read')).toBe(true);
    expect(invoke).toHaveBeenCalledWith('native_notify', { title: 'Kit', body: 'Time to read' });
  });

  it('reports a refusal', async () => {
    stubShell(() => false);
    expect(await notify('x')).toBe(false);
  });

  it('uses Notification in a browser only when already granted', async () => {
    const ctor = vi.fn();
    vi.stubGlobal('Notification', Object.assign(ctor, { permission: 'default' }));
    expect(await notify('x')).toBe(false);
    expect(ctor).not.toHaveBeenCalled();
    vi.stubGlobal('Notification', Object.assign(ctor, { permission: 'granted' }));
    expect(await notify('x', 'y')).toBe(true);
    expect(ctor).toHaveBeenCalledWith('x', { body: 'y' });
  });

  it('is false when nothing is available', async () => {
    expect(await notify('x')).toBe(false);
  });
});

describe('publishSnapshot / autostart', () => {
  const snap = { v: 1 as const, date: '2026-12-19', done: 3, total: 5 };

  it('is a no-op in a browser', async () => {
    expect(await publishSnapshot(snap)).toBe(false);
  });

  it('sends the snapshot to the shell and reports failures', async () => {
    const invoke = stubShell(() => undefined);
    expect(await publishSnapshot(snap)).toBe(true);
    expect(invoke).toHaveBeenCalledWith('native_publish_snapshot', { snapshot: snap });
    stubShell(() => {
      throw new Error('too large');
    });
    expect(await publishSnapshot(snap)).toBe(false);
  });

  it('autostart returns the resulting state, null when unsupported', async () => {
    expect(await setAutostart(true)).toBeNull();
    const invoke = stubShell((cmd) => (cmd.endsWith('is_enabled') ? true : undefined));
    expect(await setAutostart(true)).toBe(true);
    expect(invoke).toHaveBeenCalledWith('plugin:autostart|enable', undefined);
    stubShell(() => {
      throw new Error('no plugin');
    });
    expect(await setAutostart(false)).toBeNull();
  });
});

describe('onDeepLink', () => {
  it('delivers kit:// events, ignores other schemes, and unsubscribes', () => {
    const target = new EventTarget();
    vi.stubGlobal('addEventListener', target.addEventListener.bind(target));
    vi.stubGlobal('removeEventListener', target.removeEventListener.bind(target));
    const cb = vi.fn();
    const off = onDeepLink(cb);
    const fire = (detail: unknown) => target.dispatchEvent(new CustomEvent('kit:deeplink', { detail }));
    fire('kit://item/42');
    fire('https://evil.example/');
    fire(42);
    expect(cb).toHaveBeenCalledTimes(1);
    expect(cb.mock.calls[0]?.[0]).toBeInstanceOf(URL);
    expect((cb.mock.calls[0]![0] as URL).host).toBe('item');
    off();
    fire('kit://today');
    expect(cb).toHaveBeenCalledTimes(1);
  });

  it('also delivers the cold-start URL in the shell', async () => {
    const target = new EventTarget();
    vi.stubGlobal('addEventListener', target.addEventListener.bind(target));
    vi.stubGlobal('removeEventListener', target.removeEventListener.bind(target));
    stubShell((cmd) => (cmd === 'native_initial_url' ? 'kit://today' : undefined));
    const cb = vi.fn();
    onDeepLink(cb);
    await vi.waitFor(() => expect(cb).toHaveBeenCalledTimes(1));
    expect((cb.mock.calls[0]![0] as URL).href).toBe('kit://today');
  });
});

describe('installNativeBridge', () => {
  it('does nothing in a browser', async () => {
    const set = vi.fn();
    expect(await installNativeBridge({ setHapticsBackend: set })).toBe(false);
    expect(set).not.toHaveBeenCalled();
  });

  it('does not replace the web backend on desktop shells', async () => {
    stubShell(() => ({ platform: 'macos', version: '0', haptics: false, widgets: false }));
    const set = vi.fn();
    expect(await installNativeBridge({ setHapticsBackend: set })).toBe(false);
    expect(set).not.toHaveBeenCalled();
  });

  it('installs a backend that calls the shell on iOS', async () => {
    const invoke = stubShell((cmd) =>
      cmd === 'native_info' ? { platform: 'ios', version: '0', haptics: true, widgets: true } : undefined,
    );
    const set = vi.fn();
    expect(await installNativeBridge({ setHapticsBackend: set })).toBe(true);
    const backend = set.mock.calls[0]?.[0] as (k: string) => void;
    backend('light');
    expect(invoke).toHaveBeenCalledWith('native_haptic', { kind: 'light' });
  });
});

describe('reminders and appearance', () => {
  it('are inert in a browser', async () => {
    const {
      notificationPermission,
      requestNotificationPermission,
      scheduleReminders,
      setAppearance,
      nativeLog,
    } = await import('../src/index.ts');
    expect(await notificationPermission()).toBe('unsupported');
    expect(await requestNotificationPermission()).toBe('unsupported');
    expect(await scheduleReminders([{ id: 1, at: 1, title: 't' }])).toBe(false);
    expect(() => setAppearance('dark')).not.toThrow();
    expect(() => nativeLog('info', 'x')).not.toThrow();
  });

  it('call the shell commands', async () => {
    const { notificationPermission, scheduleReminders, setAppearance } = await import('../src/index.ts');
    const invoke = stubShell((cmd) => (cmd === 'native_notification_permission' ? 'granted' : 0));
    expect(await notificationPermission()).toBe('granted');
    expect(await scheduleReminders([{ id: 1, at: 5, title: 't', body: 'b' }])).toBe(true);
    expect(invoke).toHaveBeenCalledWith('native_schedule_reminders', {
      items: [{ id: 1, at: 5, title: 't', body: 'b' }],
    });
    setAppearance('light');
    expect(invoke).toHaveBeenCalledWith('native_set_appearance', { mode: 'light' });
  });

  it('caps what it sends below the iOS limit of 64 pending notifications', async () => {
    const { scheduleReminders } = await import('../src/index.ts');
    const invoke = stubShell(() => 0);
    await scheduleReminders(Array.from({ length: 100 }, (_, i) => ({ id: i, at: i, title: 't' })));
    const items = (invoke.mock.calls[0]![1] as { items: unknown[] }).items;
    expect(items).toHaveLength(60);
  });
});
