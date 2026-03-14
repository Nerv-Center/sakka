import { test, expect } from '@playwright/test'

const API = `http://localhost:${process.env.TEST_PORT || 4445}/api`

// ── Settings Export/Import ──────────────────────────────────────────

test.describe('Settings Export/Import', () => {
  test('export returns valid settings JSON', async ({ request }) => {
    const res = await request.get(`${API}/admin/settings/export`)
    expect(res.ok()).toBe(true)

    const data = await res.json()
    expect(data).toHaveProperty('version')
    expect(typeof data.version).toBe('number')
    expect(data).toHaveProperty('settings')
    expect(typeof data.settings).toBe('object')
  })

  test('export and re-import is idempotent', async ({ request }) => {
    // First export
    const res1 = await request.get(`${API}/admin/settings/export`)
    expect(res1.ok()).toBe(true)
    const export1 = await res1.json()

    // Import the same settings back
    const importRes = await request.post(`${API}/admin/settings/import`, {
      data: {
        version: export1.version,
        settings: export1.settings,
      },
    })
    expect(importRes.ok()).toBe(true)

    // Second export
    const res2 = await request.get(`${API}/admin/settings/export`)
    expect(res2.ok()).toBe(true)
    const export2 = await res2.json()

    // Settings should match
    expect(export2.version).toBe(export1.version)
    expect(export2.settings).toEqual(export1.settings)
  })

  test('import with wrong version is rejected', async ({ request }) => {
    const res = await request.post(`${API}/admin/settings/import`, {
      data: {
        version: 0,
        settings: { some_key: 'some_value' },
      },
    })
    expect(res.ok()).toBe(false)
    expect([400, 422]).toContain(res.status())
  })
})

// ── Git Settings ────────────────────────────────────────────────────

test.describe('Git Settings', () => {
  test('shows version history section', async ({ page }) => {
    await page.goto('/_kanri/settings/git')
    await expect(page.getByText('Version History')).toBeVisible()
    await expect(
      page.getByText('Automatically save versions when content changes'),
    ).toBeVisible()
    await expect(page.locator('input[type="checkbox"]')).toBeVisible()
  })

  test('shows version count', async ({ page }) => {
    await page.goto('/_kanri/settings/git')
    await expect(page.getByText('Version History')).toBeVisible()
    // Git is enabled in the test scaffold, so we should see version count
    await expect(page.getByText(/\d+ versions? saved/)).toBeVisible()
  })

  test('remote backup section shows fields', async ({ page }) => {
    await page.goto('/_kanri/settings/git')
    await expect(page.getByText('Remote Backup')).toBeVisible()

    // Remote URL input
    await expect(page.getByPlaceholder(/codeberg\.org/)).toBeVisible()

    // Authentication dropdown
    await expect(page.getByText('Authentication')).toBeVisible()
  })

  test('save git config and verify persistence', async ({ page }) => {
    await page.goto('/_kanri/settings/git')
    await expect(page.getByText('Version History')).toBeVisible()

    const checkbox = page.locator('input[type="checkbox"]')
    const wasChecked = await checkbox.isChecked()

    // Toggle the checkbox
    if (wasChecked) {
      await checkbox.uncheck()
    } else {
      await checkbox.check()
    }

    // Save
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByText('Saved', { exact: true })).toBeVisible()

    // Reload and verify it persisted
    await page.reload()
    await expect(page.getByText('Version History')).toBeVisible()
    const newCheckbox = page.locator('input[type="checkbox"]')
    if (wasChecked) {
      await expect(newCheckbox).not.toBeChecked()
    } else {
      await expect(newCheckbox).toBeChecked()
    }

    // Restore original state
    if (wasChecked) {
      await newCheckbox.check()
    } else {
      await newCheckbox.uncheck()
    }
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByText('Saved', { exact: true })).toBeVisible()
  })
})
