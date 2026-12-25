import { expect, test } from '@playwright/test';

test('create a counter, count, undo, survive a reload, open it, delete it', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));

  await page.goto('/');
  await expect(page.getByText('No counters yet')).toBeVisible();

  // create
  await page.getByRole('button', { name: 'New counter' }).click();
  await page.getByLabel('Name').fill('Glasses of water');
  await page.getByRole('button', { name: 'Create' }).click();
  const row = page.getByTestId('counter-row').filter({ hasText: 'Glasses of water' });
  await expect(row).toBeVisible();
  await expect(row.getByTestId('count')).toHaveText('0');

  // count twice, then undo the last one from the snackbar
  const add = row.getByRole('button', { name: 'Add one to Glasses of water' });
  await add.click();
  await expect(row.getByTestId('count')).toHaveText('1');
  await add.click();
  await expect(row.getByTestId('count')).toHaveText('2');
  await page.getByRole('button', { name: 'Undo' }).click();
  await expect(row.getByTestId('count')).toHaveText('1');
  await expect(page.getByTestId('grand-total')).toHaveText('Total: 1');

  // the data lives in IndexedDB: a reload brings it back
  await page.reload();
  await expect(
    page.getByTestId('counter-row').filter({ hasText: 'Glasses of water' }).getByTestId('count'),
  ).toHaveText('1');

  // detail page through the router, back with the browser button
  await page.getByRole('link', { name: /Glasses of water/ }).click();
  await expect(page).toHaveURL(/\/counters\/[0-9a-f-]{36}$/);
  await page.getByRole('button', { name: 'Add one', exact: true }).click();
  await page.goBack();
  await expect(page).toHaveURL(/\/$/);
  await expect(page.getByTestId('grand-total')).toHaveText('Total: 2');

  // the ledger tab verifies the (still empty) sealed chain
  await page.getByRole('link', { name: 'Ledger' }).click();
  await expect(page.getByTestId('chain-status')).toContainText('verified');

  // delete asks first, then hides the counter everywhere
  await page.getByRole('link', { name: 'Counters' }).click();
  await page.getByRole('button', { name: 'Delete Glasses of water' }).click();
  await expect(page.getByRole('dialog', { name: 'Delete this counter?' })).toBeVisible();
  await page.getByRole('button', { name: 'Delete', exact: true }).click();
  await expect(page.getByText('No counters yet')).toBeVisible();

  expect(errors).toEqual([]);
});
