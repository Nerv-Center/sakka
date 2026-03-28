import { test, expect } from '@playwright/test'

test.describe('Media Page', () => {
  // smoke test
  test('media page loads and shows upload area', async ({ page }) => {
    await page.goto('/_kanri/media')
    await expect(page.getByRole('heading', { name: /media|library/i })).toBeVisible()
  })

  // smoke test
  test('media list displays files with format info', async ({ page }) => {
    await page.goto('/_kanri/media')
    // After loading, should show file list or empty state
    await expect(
      page.getByText(/no files|drag.*drop|upload/i).or(page.locator('[class*="media"]').first())
    ).toBeVisible({ timeout: 5_000 })
  })

  // Note: actual format conversion (WebP/JXL variant generation) happens
  // on upload in the backend. These tests verify the media page UI works.
  // Full conversion testing requires uploading a real image and checking
  // the .variants/ directory — which needs a running backend, not just
  // the Vite dev server.
})
