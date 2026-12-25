import { expect, test } from '@playwright/test';

test('server-rendered HTML already carries the theme (no flash): inline style + bootstrap before any module', async ({
  request,
}) => {
  const html = await (await request.get('/')).text();
  const head = html.slice(0, html.indexOf('</head>'));
  expect(head).toContain('id="kit-theme"');
  expect(head).toContain(':root[data-theme=light]{color-scheme:light;');
  expect(head.indexOf('id="kit-theme"')).toBeLessThan(head.indexOf('type="module"'));
  expect(head.indexOf("localStorage.getItem('kit.theme')")).toBeLessThan(head.indexOf('type="module"'));
});

test.describe('dark system preference', () => {
  test.use({ colorScheme: 'dark' });
  test('data-theme is dark before the app boots', async ({ page }) => {
    await page.addInitScript(() => {
      document.addEventListener(
        'DOMContentLoaded',
        () => ((window as unknown as { __t: string }).__t = document.documentElement.dataset.theme ?? ''),
        { once: true },
      );
    });
    await page.goto('/#/buttons');
    expect(await page.evaluate(() => (window as unknown as { __t: string }).__t)).toBe('dark');
    const bg = await page.evaluate(() => getComputedStyle(document.body).backgroundColor);
    expect(bg).not.toBe('rgb(255, 255, 255)');
  });
});

test('re-theming: changing the seed rewrites the scheme at runtime and persists', async ({ page }) => {
  await page.goto('/#/foundations');
  await page.waitForSelector('main .g-page');
  const before = await page.evaluate(() =>
    getComputedStyle(document.documentElement).getPropertyValue('--md-sys-color-primary').trim(),
  );
  await page.getByLabel('Theme and motion settings').click();
  await page.getByRole('radio', { name: 'Seed #2ea043' }).click();
  await page.waitForTimeout(600);
  const after = await page.evaluate(() =>
    getComputedStyle(document.documentElement).getPropertyValue('--md-sys-color-primary').trim(),
  );
  expect(after).not.toBe(before);
  const stored = await page.evaluate(() => JSON.parse(localStorage.getItem('kit.theme') ?? '{}'));
  expect(stored.seed).toBe('#2ea043');
  await page.reload();
  const reloaded = await page.evaluate(() =>
    getComputedStyle(document.documentElement).getPropertyValue('--md-sys-color-primary').trim(),
  );
  expect(reloaded).toBe(after);
});

test('dark mode toggle switches data-theme and colour-scheme', async ({ page }) => {
  await page.goto('/#/foundations');
  await page.getByLabel('Theme and motion settings').click();
  await page.getByRole('button', { name: 'Dark' }).click();
  await expect.poll(() => page.evaluate(() => document.documentElement.dataset.theme)).toBe('dark');
  expect(await page.evaluate(() => document.documentElement.style.colorScheme)).toBe('dark');
});

test('reduced motion: system preference sets data-motion and removes spatial overshoot from the tokens', async ({
  browser,
}) => {
  const ctx = await browser.newContext({ reducedMotion: 'reduce' });
  const page = await ctx.newPage();
  await page.goto('/#/foundations');
  await page.waitForSelector('main .g-page');
  expect(await page.evaluate(() => document.documentElement.dataset.motion)).toBe('reduced');
  const dur = await page.evaluate(() =>
    getComputedStyle(document.documentElement).getPropertyValue('--m3e-motion-fast-spatial-easing'),
  );
  // reduced spatial spring is critically damped: the linear() curve never exceeds 1
  const values = [...dur.matchAll(/(-?\d*\.?\d+)(?= \d|\)|,)/g)].map((m) => Number(m[1]));
  expect(Math.max(...values.filter((v) => v < 5))).toBeLessThanOrEqual(1.0001);
  // loops are static
  const anim = await page.evaluate(
    () => getComputedStyle(document.querySelector('.fl') ?? document.body).animationName,
  );
  expect(anim === 'none' || anim === '').toBe(true);
  await ctx.close();
});

test('full motion keeps the expressive overshoot in the tokens', async ({ page }) => {
  await page.goto('/#/buttons');
  await page.waitForSelector('main .g-page');
  const easing = await page.evaluate(() =>
    getComputedStyle(document.documentElement).getPropertyValue('--m3e-motion-fast-spatial-easing'),
  );
  const nums = [...easing.matchAll(/(\d+\.\d+)/g)].map((m) => Number(m[1]));
  expect(Math.max(...nums)).toBeGreaterThan(1.05);
});


test('dialog: opens modal, traps focus, Escape closes and returns', async ({ page }) => {
  await page.goto('/#/overlays');
  await page.waitForSelector('main .g-page');
  await page.getByRole('button', { name: 'Basic dialog' }).click();
  const dlg = page.getByRole('dialog', { name: 'Archive this item?' });
  await expect(dlg).toBeVisible();
  await page.keyboard.press('Tab');
  await page.keyboard.press('Tab');
  await page.keyboard.press('Tab');
  expect(await page.evaluate(() => !!document.activeElement?.closest('dialog'))).toBe(true);
  await page.keyboard.press('Escape');
  await expect(dlg).toBeHidden();
});

test('snackbar with undo appears and its action works', async ({ page }) => {
  await page.goto('/#/overlays');
  await page.getByRole('button', { name: 'With action' }).click();
  await expect(page.getByText('Read 10 pages done')).toBeVisible();
  await page.getByRole('button', { name: 'Undo' }).click();
  await expect(page.getByText('Undone')).toBeVisible();
});

test('keyboard: tabs move with arrows; slider with arrows; menu with Escape', async ({ page }) => {
  await page.goto('/#/navigation');
  await page.waitForSelector('main .g-page');
  const first = page.locator('#a-tab-all');
  await first.focus();
  await page.keyboard.press('ArrowRight');
  await expect(page.locator('#a-tab-pro')).toHaveAttribute('aria-selected', 'true');

  await page.goto('/#/selection');
  await page.waitForSelector('main .g-page');
  const sl = page.getByRole('slider', { name: 'Size m' });
  await sl.focus();
  const v0 = Number(await sl.getAttribute('aria-valuenow'));
  await page.keyboard.press('ArrowRight');
  expect(Number(await sl.getAttribute('aria-valuenow'))).toBe(v0 + 1);

  await page.goto('/#/overlays');
  await page.waitForSelector('main .g-page');
  await page.getByRole('button', { name: /Range:/ }).click();
  await expect(page.getByRole('menu', { name: 'Range' })).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.getByRole('menu', { name: 'Range' })).toBeHidden();
});

test('menu positioning: JS fallback and native anchor positioning both land next to the anchor', async ({
  page,
}) => {
  await page.goto('/#/overlays');
  await page.waitForSelector('main .g-page');
  for (const forceJs of [false, true]) {
    if (forceJs) await page.getByRole('button', { name: 'Force JS positioner' }).click();
    const anchor = page.getByRole('button', { name: /Range:/ });
    await anchor.evaluate((e) => e.scrollIntoView({ block: 'start', behavior: 'instant' })); // room below, so the menu opens downward (no smooth scroll still running when the menu measures its room)
    await page.evaluate(() => window.scrollBy({ top: -200, behavior: 'instant' }));
    await anchor.click();
    const menu = page.getByRole('menu', { name: 'Range' });
    await expect(menu).toBeVisible();
    await page.waitForTimeout(300);
    const [a, m] = await Promise.all([anchor.boundingBox(), menu.boundingBox()]);
    expect(Math.abs(m!.x - a!.x)).toBeLessThan(40);
    expect(m!.y).toBeGreaterThan(a!.y + a!.height - 4);
    expect(m!.y).toBeLessThan(a!.y + a!.height + 40);
    await page.keyboard.press('Escape');
  }
});

test('RTL: dir flips the layout and slider keyboard direction', async ({ page }) => {
  await page.goto('/#/selection');
  await page.waitForSelector('main .g-page');
  await page.getByLabel('Theme and motion settings').click();
  await page.getByRole('switch', { name: 'Right to left' }).click();
  expect(await page.evaluate(() => document.documentElement.dir)).toBe('rtl');
  const sl = page.getByRole('slider', { name: 'Size m' });
  await sl.focus();
  const v0 = Number(await sl.getAttribute('aria-valuenow'));
  await page.keyboard.press('ArrowLeft'); // in RTL, left increases
  expect(Number(await sl.getAttribute('aria-valuenow'))).toBe(v0 + 1);
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
});
