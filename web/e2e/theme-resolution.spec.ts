import { test, expect } from '@playwright/test'

const API = '/api'

test.describe('Theme Resolution', () => {
  test.describe.configure({ mode: 'serial' })

  test('space theme update writes to theme_assignments', async ({ page }) => {
    // Get the example space — it exists in the scaffold
    const getRes = await page.request.get(`${API}/spaces/example`)
    expect(getRes.ok()).toBe(true)
    const space = await getRes.json()
    const originalTheme = space.theme

    // Create a test theme to assign (clone from vanilla-base)
    await page.request.post(`${API}/themes`, {
      data: { name: 'e2e-theme-test', from: 'vanilla-base' },
    }).catch(() => {})

    // Update space theme
    const updateRes = await page.request.put(`${API}/spaces/example`, {
      data: { theme: 'e2e-theme-test' },
    })
    expect(updateRes.ok()).toBe(true)
    const updated = await updateRes.json()
    expect(updated.theme).toBe('e2e-theme-test')

    // Verify theme_assignments was written (check via space GET)
    const verifyRes = await page.request.get(`${API}/spaces/example`)
    expect(verifyRes.ok()).toBe(true)
    const verified = await verifyRes.json()
    expect(verified.theme).toBe('e2e-theme-test')

    // Clean up: restore original theme
    await page.request.put(`${API}/spaces/example`, {
      data: { theme: originalTheme || '' },
    })
    await page.request.delete(`${API}/themes/e2e-theme-test`).catch(() => {})
  })

  test('space theme cleared falls back to default', async ({ page }) => {
    // Set a theme first
    await page.request.post(`${API}/themes`, {
      data: { name: 'e2e-theme-clear', from: 'vanilla-base' },
    }).catch(() => {})

    await page.request.put(`${API}/spaces/example`, {
      data: { theme: 'e2e-theme-clear' },
    })

    // Clear it
    const clearRes = await page.request.put(`${API}/spaces/example`, {
      data: { theme: '' },
    })
    expect(clearRes.ok()).toBe(true)
    const cleared = await clearRes.json()
    // Should be null/undefined (no explicit assignment)
    expect(cleared.theme).toBeFalsy()

    // Clean up
    await page.request.delete(`${API}/themes/e2e-theme-clear`).catch(() => {})
  })

  test('component config lists shape and buttons', async ({ page }) => {
    const res = await page.request.get(`${API}/components`)
    expect(res.ok()).toBe(true)
    const components = await res.json()
    const names = components.map((c: { name: string }) => c.name)
    expect(names).toContain('shape')
    expect(names).toContain('buttons')
    expect(names).toContain('cards')
  })

  test('shape component has preset key', async ({ page }) => {
    const res = await page.request.get(`${API}/components/shape/config`)
    expect(res.ok()).toBe(true)
    const config = await res.json()
    expect(config.preset).toBeDefined()
    expect(['sharp', 'soft', 'rounded']).toContain(config.preset)
  })

  test('buttons component has depth and borders keys', async ({ page }) => {
    const res = await page.request.get(`${API}/components/buttons/config`)
    expect(res.ok()).toBe(true)
    const config = await res.json()
    expect(config.depth).toBeDefined()
    expect(config.borders).toBeDefined()
  })

  test('cards component no longer has shape key', async ({ page }) => {
    const res = await page.request.get(`${API}/components/cards/config`)
    expect(res.ok()).toBe(true)
    const config = await res.json()
    // shape has been moved to global shape component
    expect(config.shape).toBeUndefined()
    // cards still has its own keys
    expect(config.depth).toBeDefined()
    expect(config.borders).toBeDefined()
    expect(config.image_style).toBeDefined()
  })

  test('shape preset can be updated', async ({ page }) => {
    // Read current
    const before = await page.request.get(`${API}/components/shape/config`)
    const beforeConfig = await before.json()

    // Update to rounded
    const updateRes = await page.request.put(`${API}/components/shape/config`, {
      data: { preset: 'rounded' },
    })
    expect(updateRes.ok()).toBe(true)
    const updated = await updateRes.json()
    expect(updated.preset).toBe('rounded')

    // Restore original
    await page.request.put(`${API}/components/shape/config`, {
      data: { preset: beforeConfig.preset },
    })
  })

  test('buttons preset can be updated', async ({ page }) => {
    const updateRes = await page.request.put(`${API}/components/buttons/config`, {
      data: { depth: 'raised', borders: 'visible' },
    })
    expect(updateRes.ok()).toBe(true)
    const updated = await updateRes.json()
    expect(updated.depth).toBe('raised')
    expect(updated.borders).toBe('visible')

    // Restore defaults
    await page.request.put(`${API}/components/buttons/config`, {
      data: { depth: 'subtle', borders: 'hairline' },
    })
  })

  // Regression: space create with theme must write to theme_assignments,
  // not the spaces.theme column. Verify via GET that theme is visible.
  test('regression: space create with theme uses theme_assignments', async ({ page }) => {
    // Create a theme to assign
    await page.request.post(`${API}/themes`, {
      data: { name: 'e2e-regression-theme', from: 'vanilla-base' },
    }).catch(() => {})

    // Create a space with theme set
    const createRes = await page.request.post(`${API}/spaces`, {
      data: { name: 'Regression Test', theme: 'e2e-regression-theme' },
    })
    expect(createRes.ok()).toBe(true)
    const created = await createRes.json()
    const slug = created.slug

    // GET should return the theme (resolved from theme_assignments)
    const getRes = await page.request.get(`${API}/spaces/${slug}`)
    expect(getRes.ok()).toBe(true)
    const space = await getRes.json()
    expect(space.theme).toBe('e2e-regression-theme')

    // Clean up
    await page.request.delete(`${API}/spaces/${slug}/categories/general`).catch(() => {})
    await page.request.delete(`${API}/spaces/${slug}`).catch(() => {})
    await page.request.delete(`${API}/themes/e2e-regression-theme`).catch(() => {})
  })

  // Regression: space list must not N+1 query — themes should be present
  // in list results without per-space queries.
  test('regression: space list includes theme from assignments', async ({ page }) => {
    // Set a theme on the example space
    await page.request.post(`${API}/themes`, {
      data: { name: 'e2e-list-theme', from: 'vanilla-base' },
    }).catch(() => {})
    await page.request.put(`${API}/spaces/example`, {
      data: { theme: 'e2e-list-theme' },
    })

    // List should include the theme
    const listRes = await page.request.get(`${API}/spaces`)
    expect(listRes.ok()).toBe(true)
    const spaces = await listRes.json()
    const example = spaces.find((s: { slug: string }) => s.slug === 'example')
    expect(example).toBeDefined()
    expect(example.theme).toBe('e2e-list-theme')

    // Clean up
    await page.request.put(`${API}/spaces/example`, { data: { theme: '' } })
    await page.request.delete(`${API}/themes/e2e-list-theme`).catch(() => {})
  })
})
