import { defineConfig } from '@playwright/test';

// Chromium on this host: use the wrapper, never chrome.bin and never `playwright install`.
const executablePath =
  process.env.CHROMIUM_PATH ?? '/var/lib/hermes/.hermes/tools/chromium-1208/chrome-linux/chrome';
const port = Number(process.env.E2E_PORT ?? 4174);
const outDir = process.env.E2E_OUT ?? 'dist';

export default defineConfig({
  testDir: 'e2e',
  timeout: 60_000,
  fullyParallel: false,
  workers: 1,
  reporter: [['list']],
  use: {
    baseURL: `http://127.0.0.1:${port}`,
    viewport: { width: 390, height: 844 },
    launchOptions: { executablePath },
  },
  webServer: {
    // test mode keeps the window.__counter hook; production strips it
    command: `npx vite build --mode test --outDir ${outDir} && npx vite preview --outDir ${outDir} --host 127.0.0.1 --port ${port} --strictPort`,
    url: `http://127.0.0.1:${port}`,
    reuseExistingServer: true,
    timeout: 180_000,
  },
});
