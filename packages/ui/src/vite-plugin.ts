import { fileURLToPath } from 'node:url';
import type { HtmlTagDescriptor, Plugin } from 'vite';

/**
 * Vite plugin: inlines the no-flash theme bootstrap and the default theme CSS into index.html, so the very
 * first paint is already themed (light/dark resolved before any CSS paints).
 * The colour library only ships extensionless ESM, so it is loaded through Vite's SSR loader.
 */
export function kitTheme(opts: { seed?: string } = {}): Plugin {
  let cached: Promise<{ id: string; css: string; bootstrap: string }> | undefined;
  const load = async () => {
    const { createServer } = await import('vite');
    const server = await createServer({
      configFile: false,
      logLevel: 'silent',
      appType: 'custom',
      server: { middlewareMode: true, hmr: false, ws: false },
      optimizeDeps: { noDiscovery: true },
      ssr: { noExternal: ['@material/material-color-utilities'] },
    });
    try {
      const mod = await server.ssrLoadModule(fileURLToPath(new URL('./tokens/theme.ts', import.meta.url)));
      const cfg = { ...mod.DEFAULT_THEME, ...(opts.seed ? { seed: opts.seed } : {}) };
      return {
        id: mod.THEME_STYLE_ID as string,
        css: mod.themeCss(cfg) as string,
        bootstrap: mod.THEME_BOOTSTRAP as string,
      };
    } finally {
      await server.close();
    }
  };
  return {
    name: 'kit-theme',
    async transformIndexHtml(): Promise<HtmlTagDescriptor[]> {
      cached ??= load();
      const t = await cached;
      return [
        { tag: 'meta', injectTo: 'head-prepend', attrs: { name: 'color-scheme', content: 'light dark' } },
        { tag: 'style', injectTo: 'head-prepend', attrs: { id: t.id }, children: t.css },
        { tag: 'script', injectTo: 'head-prepend', children: t.bootstrap },
      ];
    },
  };
}
