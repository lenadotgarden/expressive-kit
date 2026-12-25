import { defineConfig } from '@playwright/test';

// Chromium on this host: use the wrapper, never chrome.bin and never `playwright install`.
const executablePath =
  process.env.CHROMIUM_PATH ?? '/var/lib/hermes/.hermes/tools/chromium-1208/chrome-linux/chrome';

export default defineConfig({
  testDir: 'e2e',
  timeout: 60_000,
  fullyParallel: false,
  workers: 1,
  reporter: [['list']],
  use: {
    baseURL: 'http://127.0.0.1:5180',
    viewport: { width: 360, height: 800 },
    launchOptions: { executablePath },
  },
  webServer: {
    command: 'npm run preview',
    url: 'http://127.0.0.1:5180',
    reuseExistingServer: true,
    timeout: 60_000,
  },
});
