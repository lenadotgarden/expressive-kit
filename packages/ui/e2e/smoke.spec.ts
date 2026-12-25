import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, type Page, test } from '@playwright/test';
import { PAGE_IDS } from '../gallery/page-ids';

const axeSource = readFileSync(join(process.cwd(), '../../node_modules/axe-core/axe.min.js'), 'utf8');

async function open(page: Page, id: string) {
  const errors: string[] = [];
  page.on('console', (m) => {
    if (m.type() === 'error') errors.push(`console: ${m.text()}`);
  });
  page.on('pageerror', (e) => errors.push(`pageerror: ${e.message}`));
  page.on('response', (r) => {
    if (r.status() >= 400) errors.push(`http ${r.status()} ${r.url()}`);
  });
  await page.goto(`/#/${id}`);
  await page.waitForSelector(`main[data-page="${id}"] .g-page`);
  await page.evaluate(() => document.fonts.ready);
  await page.waitForTimeout(500);
  return errors;
}

/** Interactive controls whose touch target (box or ::after hit area) is smaller than 48 px. */
async function smallTargets(page: Page) {
  return page.evaluate(() => {
    const sel =
      'button, a[href], input:not([type=hidden]), textarea, select, [role=slider], [role=switch], [role=tab], [role=menuitem], [role=option], [role=gridcell] > button, summary';
    const out: string[] = [];
    let exempt = 0;
    for (const el of Array.from(document.querySelectorAll<HTMLElement>(sel))) {
      if (el.closest('[inert], [hidden], .sr-only, dialog:not([open])')) continue;
      const r = el.getBoundingClientRect();
      if (r.width === 0 || r.height === 0) continue;
      if (el.closest('[data-touch-exempt]')) {
        exempt++;
        continue;
      }
      const after = getComputedStyle(el, '::after');
      const aw = after.content !== 'none' ? Number.parseFloat(after.width) || 0 : 0;
      const ah = after.content !== 'none' ? Number.parseFloat(after.height) || 0 : 0;
      const w = Math.max(r.width, aw);
      const h = Math.max(r.height, ah);
      if (w < 47.5 || h < 47.5)
        out.push(
          `${el.tagName.toLowerCase()}.${(el.className?.toString() ?? '').split(' ').slice(0, 3).join('.')} "${(el.getAttribute('aria-label') ?? el.textContent ?? '').trim().slice(0, 24)}" ${Math.round(w)}x${Math.round(h)}`,
        );
    }
    return { small: out, exempt };
  });
}

async function runAxe(page: Page) {
  await page.evaluate(axeSource);
  return page.evaluate(async () => {
    // @ts-expect-error axe is injected
    const res = await window.axe.run(document, {
      runOnly: {
        type: 'tag',
        values: ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa', 'best-practice'],
      },
      rules: {
        region: { enabled: false },
        'landmark-one-main': { enabled: false },
        'page-has-heading-one': { enabled: false },
        'scrollable-region-focusable': { enabled: true },
      },
    });
    return res.violations.map(
      (v: { id: string; nodes: Array<{ target: unknown[]; failureSummary?: string }> }) => ({
        id: v.id,
        nodes: v.nodes
          .slice(0, 4)
          .map(
            (n) => `${n.target.join(' ')} :: ${(n.failureSummary ?? '').split('\n').slice(0, 2).join(' | ')}`,
          ),
      }),
    );
  });
}

test.describe('gallery pages', () => {
  for (const scheme of ['light', 'dark'] as const) {
    test.describe(scheme, () => {
      test.use({ colorScheme: scheme });
      for (const id of PAGE_IDS) {
        test(`${id}: no console errors, no horizontal overflow at 360px, touch targets >= 48px, axe clean`, async ({
          page,
        }) => {
          const errors = await open(page, id);
          expect(await page.evaluate(() => document.documentElement.dataset.theme)).toBe(scheme);

          const overflow = await page.evaluate(() => ({
            sw: document.documentElement.scrollWidth,
            iw: window.innerWidth,
            bsw: document.body.scrollWidth,
          }));
          expect
            .soft(overflow.sw, `scrollWidth ${overflow.sw} > ${overflow.iw}`)
            .toBeLessThanOrEqual(overflow.iw);
          expect.soft(overflow.bsw).toBeLessThanOrEqual(overflow.iw);

          const { small, exempt } = await smallTargets(page);
          expect.soft(small, `controls below 48 px (exempt dense grids: ${exempt})`).toEqual([]);

          const violations = await runAxe(page);
          expect.soft(violations).toEqual([]);

          expect.soft(errors).toEqual([]);
        });
      }
    });
  }
});
