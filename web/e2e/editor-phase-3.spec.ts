import { test, expect } from '@playwright/test'

// Auth is cookie-based (sakka_session) — the storageState from global-setup
// injects it automatically into every test context. We don't need to read the
// auth state manually; all request fixture calls are already authenticated.

const BASE_URL = `http://localhost:${process.env.TEST_PORT || 4445}`
const API = `${BASE_URL}/api`

test.describe('Editor Phase 3 — new chrome', () => {
  // Unique slug per test run to avoid cross-run contamination in the test DB.
  const slug = `phase3-e2e-${Date.now()}`

  test.afterAll(async ({ request }) => {
    // Soft-delete then permanently remove the test post, ignoring errors so
    // cleanup never causes a secondary failure.
    await request.delete(`${API}/spaces/example/general/posts/${slug}`).catch(() => {})
    await request.delete(`${API}/trash/example/general/${slug}`).catch(() => {})
  })

  test('full workflow: write -> tabs -> settings -> publish via confirmation modal', async ({ page, request }) => {
    // ── Create the draft via API so the editor opens to an existing post ─────
    // Using the request fixture which carries the sakka_session cookie from
    // storageState, so no manual Authorization header is needed.
    const longBody = [
      '#import "sakka.typ": youtube, media, accordion, sort-table',
      '',
      '= Initial heading',
      '',
      'Lorem ipsum dolor sit amet, consectetur adipiscing elit.',
      '',
      'Sed do eiusmod tempor incididunt ut labore et dolore magna aliqua.',
      'Ut enim ad minim veniam, quis nostrud exercitation ullamco laboris',
      'nisi ut aliquip ex ea commodo consequat. Duis aute irure dolor in',
      'reprehenderit in voluptate velit esse cillum dolore eu fugiat nulla',
      'pariatur. Excepteur sint occaecat cupidatat non proident, sunt in',
      'culpa qui officia deserunt mollit anim id est laborum.',
    ].join('\n')

    const createRes = await request.post(`${API}/spaces/example/general/posts`, {
      data: {
        title: 'Initial title',
        body: longBody,
        slug,
        draft: true,
        visibility: 'public',
      },
    })
    expect(createRes.status()).toBe(200)

    // ── Open the editor for the draft ────────────────────────────────────────
    await page.goto(`/_kanri/editor/example/general/${slug}`)

    // Wait for the manuscript head to render — this is the definitive signal
    // that the new chrome has fully loaded (post data fetched + Vue rendered).
    await expect(page.locator('[data-testid="head-title"]')).toBeVisible({ timeout: 15000 })

    // ── Verify the new chrome elements are rendering ─────────────────────────

    // Left rail
    await expect(page.locator('[data-testid="left-rail-back"]')).toBeVisible()
    await expect(page.locator('[data-testid="left-rail-save-dot"]')).toBeVisible()

    // Top bar breadcrumb — space crumb is always rendered when a space is set
    await expect(page.locator('[data-testid="top-bar-crumb-space"]')).toBeVisible()

    // Tab strip — all four tabs
    for (const tab of ['editor', 'attachments', 'versions', 'settings'] as const) {
      await expect(page.locator(`[data-testid="tab-${tab}"]`)).toBeVisible()
    }

    // ── Manuscript head: click-to-edit title ─────────────────────────────────
    await page.locator('[data-testid="head-title"]').click()

    const titleInput = page.locator('[data-testid="head-title-input"]')
    await expect(titleInput).toBeVisible({ timeout: 3000 })
    await titleInput.fill('Phase 3 E2E Test Post')
    await titleInput.press('Enter')

    // After Enter the input commits and the read-only h1 returns
    await expect(page.locator('[data-testid="head-title"]')).toBeVisible({ timeout: 3000 })
    await expect(page.locator('[data-testid="head-title"]')).toContainText('Phase 3 E2E Test Post')

    // ── Add a tag via the chip editor ────────────────────────────────────────
    await page.locator('[data-testid="head-chip-add"]').click()
    const chipInput = page.locator('[data-testid="head-chip-input"]')
    await expect(chipInput).toBeVisible({ timeout: 3000 })
    await chipInput.fill('e2e-phase-3')
    await chipInput.press('Enter')

    // The chip should appear in the chips row
    await expect(page.locator('[data-testid="head-chip-e2e-phase-3"]')).toBeVisible({ timeout: 3000 })

    // ── Switch between tabs, verify URL query param ──────────────────────────
    await page.locator('[data-testid="tab-attachments"]').click()
    await expect(page).toHaveURL(/[?&]tab=attachments/, { timeout: 3000 })

    await page.locator('[data-testid="tab-versions"]').click()
    await expect(page).toHaveURL(/[?&]tab=versions/, { timeout: 3000 })

    await page.locator('[data-testid="tab-settings"]').click()
    await expect(page).toHaveURL(/[?&]tab=settings/, { timeout: 3000 })

    // ── Settings sub-nav ─────────────────────────────────────────────────────
    // Navigate to the Identity section — should push ?section=identity
    await page.locator('[data-testid="settings-nav-identity"]').click()
    await expect(page).toHaveURL(/section=identity/, { timeout: 3000 })

    // Navigate back to Publishing — the default section strips section= from URL
    await page.locator('[data-testid="settings-nav-publishing"]').click()
    await expect(page).not.toHaveURL(/section=/, { timeout: 3000 })

    // ── Save draft via tab strip ──────────────────────────────────────────────
    // Switch back to the editor tab first so the save button is reachable
    await page.locator('[data-testid="tab-editor"]').click()
    await expect(page).not.toHaveURL(/[?&]tab=/, { timeout: 3000 })

    // tab-save-btn is always present; for a draft it says "Save Draft"
    const saveBtn = page.locator('[data-testid="tab-save-btn"]')
    await expect(saveBtn).toBeVisible()
    // Wait until it's enabled (canSave becomes true after the post loads)
    await expect(saveBtn).not.toBeDisabled({ timeout: 5000 })
    await saveBtn.click()

    // Poll the API until the title change reaches the server
    await expect.poll(
      async () => {
        const res = await request.get(`${API}/spaces/example/general/posts/${slug}`)
        if (!res.ok()) return null
        const data = await res.json()
        return data.title
      },
      { timeout: 10000, intervals: [500, 1000, 1000, 2000] },
    ).toBe('Phase 3 E2E Test Post')

    // Confirm the tag was persisted and the post is still a draft
    const draftRes = await request.get(`${API}/spaces/example/general/posts/${slug}`)
    expect(draftRes.ok()).toBe(true)
    const draftData = await draftRes.json()
    expect(draftData.tags).toContain('e2e-phase-3')
    expect(draftData.draft).toBe(true)

    // ── Publish via tab strip Publish button + confirmation modal ────────────
    // tab-publish-btn is only rendered for draft posts
    const publishBtn = page.locator('[data-testid="tab-publish-btn"]')
    await expect(publishBtn).toBeVisible({ timeout: 5000 })
    await expect(publishBtn).not.toBeDisabled({ timeout: 3000 })
    await publishBtn.click()

    // The PublishConfirmModal should appear; the confirm action button carries
    // data-testid="publish-modal-confirm" (it is the button, not the wrapper)
    const confirmBtn = page.locator('[data-testid="publish-modal-confirm"]')
    await expect(confirmBtn).toBeVisible({ timeout: 5000 })
    await confirmBtn.click()

    // ── Verify publish via API ────────────────────────────────────────────────
    await expect.poll(
      async () => {
        const res = await request.get(`${API}/spaces/example/general/posts/${slug}`)
        if (!res.ok()) return null
        const data = await res.json()
        return data.draft
      },
      { timeout: 10000, intervals: [500, 1000, 1000, 2000] },
    ).toBe(false)

    const publishedRes = await request.get(`${API}/spaces/example/general/posts/${slug}`)
    expect(publishedRes.ok()).toBe(true)
    const published = await publishedRes.json()
    expect(published.draft).toBe(false)
    expect(published.title).toBe('Phase 3 E2E Test Post')
    expect(published.tags).toContain('e2e-phase-3')
  })
})
