// Downscales the 1024 px master icons of an app into the sizes the manifest, favicon and iOS home screen need, with
// the host Chromium (Playwright). Generic: the app names its folders.
//
//   node scripts/icons.mjs --src web/icons --out web/public
//
// Masters expected in --src (1024 px PNG): icon-1024.png, emoji-1024.png (the glyph alone, for favicons),
// icon-ios-1024.png (full-bleed and opaque: iOS rounds the corners itself and paints transparent pixels black) and
// icon-maskable-1024.png. Writes icon-192/512.png, favicon-32.png, apple-touch-icon.png, icon-maskable-512.png and
// favicon.ico into --out. The PNG/ICO are committed by the app; only rerun when the masters change.
// Chromium path: CHROMIUM_PATH (default: the host wrapper; never `playwright install`).
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { chromium } from '@playwright/test';

const arg = (n, d) => {
  const i = process.argv.indexOf(`--${n}`);
  return i > 0 ? process.argv[i + 1] : d;
};
const src = resolve(arg('src', 'web/icons'));
const pub = resolve(arg('out', 'web/public'));
mkdirSync(pub, { recursive: true });
const executablePath =
  process.env.CHROMIUM_PATH ?? '/var/lib/hermes/.hermes/tools/chromium-1208/chrome-linux/chrome';
const jobs = [
  ['icon-1024.png', 'icon-192.png', 192],
  ['icon-1024.png', 'icon-512.png', 512],
  // the emoji alone at tab size: the squircle only costs pixels at 16/32
  ['emoji-1024.png', 'favicon-32.png', 32],
  // iOS rounds the corners itself and paints transparent pixels black: full-bleed, opaque
  ['icon-ios-1024.png', 'apple-touch-icon.png', 180],
  ['icon-maskable-1024.png', 'icon-maskable-512.png', 512],
];
const browser = await chromium.launch({ executablePath });
const cache = new Map();
async function render(file, size) {
  const key = `${file}@${size}`;
  if (cache.has(key)) return cache.get(key);
  const data = readFileSync(resolve(src, file)).toString('base64');
  const page = await browser.newPage({ viewport: { width: size, height: size } });
  await page.setContent(
    `<style>html,body{margin:0;background:transparent}img{display:block;width:${size}px;height:${size}px}</style><img src="data:image/png;base64,${data}">`,
  );
  await page.waitForFunction(() => document.images[0]?.complete);
  const buf = await page.screenshot({
    omitBackground: true,
    clip: { x: 0, y: 0, width: size, height: size },
  });
  await page.close();
  cache.set(key, buf);
  return buf;
}
for (const [from, out, size] of jobs) {
  writeFileSync(resolve(pub, out), await render(from, size));
  console.log('wrote', out);
}
// favicon.ico: PNG-compressed 16/32/48 of the emoji alone
const sizes = [16, 32, 48];
const pngs = await Promise.all(sizes.map((s) => render('emoji-1024.png', s)));
const head = Buffer.alloc(6 + 16 * sizes.length);
head.writeUInt16LE(1, 2);
head.writeUInt16LE(sizes.length, 4);
let offset = head.length;
sizes.forEach((s, i) => {
  const e = 6 + 16 * i;
  head.writeUInt8(s, e);
  head.writeUInt8(s, e + 1);
  head.writeUInt16LE(1, e + 4);
  head.writeUInt16LE(32, e + 6);
  head.writeUInt32LE(pngs[i].length, e + 8);
  head.writeUInt32LE(offset, e + 12);
  offset += pngs[i].length;
});
writeFileSync(resolve(pub, 'favicon.ico'), Buffer.concat([head, ...pngs]));
console.log('wrote favicon.ico');
await browser.close();
