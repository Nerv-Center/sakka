import { test, expect } from '@playwright/test'

const API = `http://localhost:${process.env.TEST_PORT || 4445}/api`

async function triggerBuild(request: any) {
  const res = await request.post(`${API}/build`)
  if (!res.ok()) {
    const body = await res.text()
    throw new Error(`Build failed (${res.status()}): ${body}`)
  }
}

async function setVisibility(request: any, slug: string, visibility: string) {
  const res = await request.put(`${API}/spaces/${slug}`, {
    data: { visibility },
  })
  if (!res.ok()) {
    const body = await res.text()
    throw new Error(`Set visibility failed (${res.status()}): ${body}`)
  }
}

test.describe('Space visibility', () => {
  // Restore example space to public after all tests
  test.afterAll(async ({ request }) => {
    await setVisibility(request, 'example', 'public')
    await triggerBuild(request)
  })

  test('public space appears in reader nav', async ({ page, request }) => {
    await setVisibility(request, 'example', 'public')
    await triggerBuild(request)

    // Check reader home page has the space in nav
    const res = await page.goto('/')
    expect(res?.ok()).toBeTruthy()
    const nav = page.locator('nav')
    await expect(nav.getByText('Example')).toBeVisible()
  })

  test('unlisted space hidden from nav but URL still works', async ({ page, request }) => {
    await setVisibility(request, 'example', 'unlisted')
    await triggerBuild(request)

    // Nav should NOT contain the space
    await page.goto('/')
    const nav = page.locator('nav')
    await expect(nav.getByText('Example')).not.toBeVisible()

    // But the space page should still be accessible
    const res = await page.goto('/blogs/example/')
    expect(res?.status()).toBe(200)
  })

  test('private space returns 404 and hidden from nav', async ({ page, request }) => {
    await setVisibility(request, 'example', 'private')
    await triggerBuild(request)

    // Nav should NOT contain the space
    await page.goto('/')
    const nav = page.locator('nav')
    await expect(nav.getByText('Example')).not.toBeVisible()

    // Space page should 404
    const res = await page.goto('/blogs/example/')
    expect(res?.status()).toBe(404)
  })

  test('private space excluded from sitemap', async ({ page, request }) => {
    await setVisibility(request, 'example', 'private')
    await triggerBuild(request)

    const res = await page.goto('/sitemap.xml')
    const body = await res?.text() ?? ''
    expect(body).not.toContain('/blogs/example/')
  })

  test('private space excluded from feed', async ({ page, request }) => {
    await setVisibility(request, 'example', 'private')
    await triggerBuild(request)

    const res = await page.goto('/feed.xml')
    const body = await res?.text() ?? ''
    // The scaffold hello-world post should not appear in the global feed
    expect(body).not.toContain('hello-world')
  })
})

test.describe('Space visibility UI', () => {
  test.afterAll(async ({ request }) => {
    await setVisibility(request, 'example', 'public')
    await triggerBuild(request)
  })

  test('visibility section shows in space editor', async ({ page }) => {
    await page.goto('/_kanri/spaces/example')
    await expect(page.getByRole('heading', { name: 'Visibility' })).toBeVisible()

    const visSelect = page.locator('select').filter({ hasText: 'Public — listed everywhere, visible to all' }).first()
    await expect(visSelect).toBeVisible()
  })

  test('change visibility to unlisted and save', async ({ page, request }) => {
    await page.goto('/_kanri/spaces/example')

    // Change visibility to unlisted
    const visSelect = page.locator('select').filter({ hasText: 'Public — listed everywhere, visible to all' }).first()
    await visSelect.selectOption('unlisted')

    // Save
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByText('Saved')).toBeVisible({ timeout: 5000 })

    // Verify via API
    const res = await request.get(`${API}/spaces/example`)
    const data = await res.json()
    expect(data.visibility).toBe('unlisted')

    // Restore
    await setVisibility(request, 'example', 'public')
  })

  test('private visibility shows warning', async ({ page }) => {
    await page.goto('/_kanri/spaces/example')

    const visSelect = page.locator('select').filter({ hasText: 'Public — listed everywhere, visible to all' }).first()
    await visSelect.selectOption('private')

    await expect(page.getByText('All posts in this space will be invisible to visitors.')).toBeVisible()
  })

  test('default post visibility dropdown works', async ({ page, request }) => {
    await page.goto('/_kanri/spaces/example')

    // Change default post visibility to unlisted
    const defaultVisSelect = page.locator('select').filter({ hasText: 'Public (default)' }).first()
    await defaultVisSelect.selectOption('unlisted')

    // Save
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByText('Saved')).toBeVisible({ timeout: 5000 })

    // Verify via API
    const res = await request.get(`${API}/spaces/example`)
    const data = await res.json()
    expect(data.default_visibility).toBe('unlisted')

    // Restore
    await request.put(`${API}/spaces/example`, {
      data: { default_visibility: '' },
    })
  })
})
