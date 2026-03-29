import { test, expect } from '@playwright/test'

test.describe('Components Page', () => {
  test('lists all registered components', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/_kanri/components')
    await expect(page.getByRole('heading', { name: 'Components' })).toBeVisible()

    // All three built-in components should appear
    await expect(page.getByRole('heading', { name: 'Spoiler' })).toBeVisible()
    await expect(page.getByRole('heading', { name: 'Carousel' })).toBeVisible()
    await expect(page.getByRole('heading', { name: 'Compare' })).toBeVisible()
  })

  test('search filters components', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/_kanri/components')
    await expect(page.getByRole('heading', { name: 'Components' })).toBeVisible()

    await page.getByPlaceholder('Search components...').fill('compare')

    // Compare should remain, others should disappear
    await expect(page.getByRole('heading', { name: 'Compare' })).toBeVisible()
    await expect(page.getByRole('heading', { name: 'Spoiler' })).not.toBeVisible()
    await expect(page.getByRole('heading', { name: 'Carousel' })).not.toBeVisible()
  })

  test('clicking component card navigates to editor', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/_kanri/components')
    await expect(page.getByRole('heading', { name: 'Components' })).toBeVisible()

    // Click the Compare card
    await page.getByRole('heading', { name: 'Compare' }).click()
    await expect(page).toHaveURL(/\/_kanri\/components\/compare/)
  })
})

test.describe('Compare Editor', () => {
  test('loads with group tabs', async ({ page }) => {
    await page.goto('/_kanri/components/compare')
    await expect(page.locator('.activity-bar')).toBeVisible()

    // Should show Style and Labels group tabs
    await expect(page.getByRole('button', { name: 'Style' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Labels' })).toBeVisible()
  })

  test('preview iframe loads fixture', async ({ page }) => {
    await page.goto('/_kanri/components/compare')
    await expect(page.locator('.activity-bar')).toBeVisible()

    const iframe = page.locator('iframe')
    await expect(iframe).toBeVisible()
    const src = await iframe.getAttribute('src')
    expect(src).toContain('/api/components/compare/fixture')
  })

  test('Style group shows handle controls', async ({ page }) => {
    await page.goto('/_kanri/components/compare')
    await expect(page.locator('.activity-bar')).toBeVisible()

    // Style is the default group — handle controls should be visible
    await expect(page.getByText('Handle color')).toBeVisible()
    await expect(page.getByText('Handle width')).toBeVisible()
  })

  test('switching to Labels group shows label controls', async ({ page }) => {
    await page.goto('/_kanri/components/compare')
    await expect(page.locator('.activity-bar')).toBeVisible()

    await page.getByRole('button', { name: 'Labels' }).click()
    await expect(page.getByText('Show labels')).toBeVisible()

    // Style controls should no longer be visible
    await expect(page.getByText('Handle color')).not.toBeVisible()
  })

  test('changing handle width marks as unsaved', async ({ page }) => {
    await page.goto('/_kanri/components/compare')
    await expect(page.locator('.activity-bar')).toBeVisible()
    await expect(page.getByText('Unsaved changes')).not.toBeVisible()

    // Drag the handle width slider
    const slider = page.locator('input[type="range"]')
    await slider.fill('5')

    await expect(page.getByText('Unsaved changes')).toBeVisible()

    // Save and verify the change persists after reload
    await page.getByRole('button', { name: 'Save', exact: true }).click()
    await expect(page.getByText('Unsaved changes')).not.toBeVisible()

    await page.reload()
    await expect(page.locator('.activity-bar')).toBeVisible()
    await expect(page.locator('input[type="range"]')).toHaveValue('5')

    // Restore default
    await slider.fill('3')
    await page.getByRole('button', { name: 'Save', exact: true }).click()
    await expect(page.getByText('Unsaved changes')).not.toBeVisible()
  })

  test('back button returns to components list', async ({ page }) => {
    await page.goto('/_kanri/components/compare')
    await expect(page.locator('.activity-bar')).toBeVisible()

    await page.getByRole('button', { name: 'Components' }).click()
    await expect(page).toHaveURL(/\/_kanri\/components$/)
  })

  test('save persists handle width change', async ({ page }) => {
    await page.goto('/_kanri/components/compare')
    await expect(page.locator('.activity-bar')).toBeVisible()

    // Change handle width
    const slider = page.locator('input[type="range"]')
    await slider.fill('5')
    await expect(page.getByText('Unsaved changes')).toBeVisible()

    // Save
    await page.getByRole('button', { name: 'Save', exact: true }).click()
    await expect(page.getByText('Unsaved changes')).not.toBeVisible()

    // Reload and verify it persisted
    await page.reload()
    await expect(page.locator('.activity-bar')).toBeVisible()
    await expect(page.locator('input[type="range"]')).toHaveValue('5')

    // Restore default
    await slider.fill('3')
    await page.getByRole('button', { name: 'Save', exact: true }).click()
    await expect(page.getByText('Unsaved changes')).not.toBeVisible()
  })

  test('save persists show_labels toggle', async ({ page }) => {
    await page.goto('/_kanri/components/compare')
    await expect(page.locator('.activity-bar')).toBeVisible()

    // Switch to Labels tab
    await page.getByRole('button', { name: 'Labels' }).click()
    await expect(page.getByText('Show labels')).toBeVisible()

    // Uncheck show_labels
    const checkbox = page.locator('input[type="checkbox"]')
    await checkbox.uncheck()
    await expect(page.getByText('Unsaved changes')).toBeVisible()

    // Save
    await page.getByRole('button', { name: 'Save', exact: true }).click()
    await expect(page.getByText('Unsaved changes')).not.toBeVisible()

    // Reload and verify
    await page.reload()
    await expect(page.locator('.activity-bar')).toBeVisible()
    await page.getByRole('button', { name: 'Labels' }).click()
    await expect(page.locator('input[type="checkbox"]')).not.toBeChecked()

    // Restore default
    await page.locator('input[type="checkbox"]').check()
    await page.getByRole('button', { name: 'Save', exact: true }).click()
    await expect(page.getByText('Unsaved changes')).not.toBeVisible()
  })
})

test.describe('Spoiler Editor', () => {
  test('loads with group tabs including Label', async ({ page }) => {
    await page.goto('/_kanri/components/spoiler')
    await expect(page.locator('.activity-bar')).toBeVisible()

    await expect(page.getByRole('button', { name: 'Blur' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Box' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Mosaic' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Label' })).toBeVisible()
  })

  test('Label tab shows preset chips', async ({ page }) => {
    await page.goto('/_kanri/components/spoiler')
    await expect(page.locator('.activity-bar')).toBeVisible()

    await page.getByRole('button', { name: 'Label' }).click()

    // All preset chips should be visible
    await expect(page.getByRole('button', { name: 'Spoiler' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'NSFW' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Content Warning' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Answer' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Hidden' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Custom' })).toBeVisible()
  })

  test('Label tab shows icon picker and preview', async ({ page }) => {
    await page.goto('/_kanri/components/spoiler')
    await expect(page.locator('.activity-bar')).toBeVisible()

    await page.getByRole('button', { name: 'Label' }).click()

    // Icon picker heading
    await expect(page.getByText('Button icon')).toBeVisible()

    // Preview section (use label locator to avoid matching other "Preview" elements)
    await expect(page.locator('label', { hasText: 'Preview' })).toBeVisible()

    // Language selector in preview
    await expect(page.locator('select')).toBeVisible()
  })

  test('selecting preset updates preview and marks unsaved', async ({ page }) => {
    await page.goto('/_kanri/components/spoiler')
    await expect(page.locator('.activity-bar')).toBeVisible()

    await page.getByRole('button', { name: 'Label' }).click()

    // Select NSFW preset
    await page.getByRole('button', { name: 'NSFW' }).click()

    // Should show unsaved
    await expect(page.getByText('Unsaved changes')).toBeVisible()

    // Preview should contain NSFW text
    const preview = page.locator('.bg-gray-900')
    await expect(preview).toContainText('NSFW')

    // Save and verify the preset persists after reload
    await page.getByRole('button', { name: 'Save', exact: true }).click()
    await expect(page.getByText('Unsaved changes')).not.toBeVisible()

    await page.reload()
    await expect(page.locator('.activity-bar')).toBeVisible()
    await page.getByRole('button', { name: 'Label' }).click()
    const nsfwBtn = page.getByRole('button', { name: 'NSFW', exact: true })
    await expect(nsfwBtn).toHaveClass(/bg-indigo-500/)

    // Restore default (Spoiler)
    await page.getByRole('button', { name: 'Spoiler' }).click()
    await page.getByRole('button', { name: 'Save', exact: true }).click()
    await expect(page.getByText('Unsaved changes')).not.toBeVisible()
  })

  test('i18n translations section is collapsible', async ({ page }) => {
    await page.goto('/_kanri/components/spoiler')
    await expect(page.locator('.activity-bar')).toBeVisible()

    await page.getByRole('button', { name: 'Label' }).click()

    // Translations section starts collapsed — language inputs not visible
    await expect(page.locator('input[placeholder="English"]')).not.toBeVisible()

    // Click to expand
    await page.getByText(/Translations/).click()

    // Now language inputs should be visible
    await expect(page.locator('input[placeholder="English"]')).toBeVisible()
    await expect(page.locator('input[placeholder="日本語"]')).toBeVisible()
  })

  test('editing translation switches to Custom preset', async ({ page }) => {
    await page.goto('/_kanri/components/spoiler')
    await expect(page.locator('.activity-bar')).toBeVisible()

    await page.getByRole('button', { name: 'Label' }).click()

    // Start with Spoiler preset selected (default)
    // Expand translations
    await page.getByText(/Translations/).click()

    // Edit the English translation
    const enInput = page.locator('input[placeholder="English"]')
    await enInput.fill('My custom label')

    // The preset should switch to Custom (indicated by active state)
    const customBtn = page.getByRole('button', { name: 'Custom' })
    await expect(customBtn).toHaveClass(/bg-indigo-500/)
  })

  test('preset selection persists after save and reload', async ({ page }) => {
    await page.goto('/_kanri/components/spoiler')
    await expect(page.locator('.activity-bar')).toBeVisible()

    await page.getByRole('button', { name: 'Label' }).click()

    // Select Answer preset
    await page.getByRole('button', { name: 'Answer' }).click()
    await expect(page.getByText('Unsaved changes')).toBeVisible()

    // Save
    await page.getByRole('button', { name: 'Save', exact: true }).click()
    await expect(page.getByText('Unsaved changes')).not.toBeVisible()

    // Reload and verify
    await page.reload()
    await expect(page.locator('.activity-bar')).toBeVisible()
    await page.getByRole('button', { name: 'Label' }).click()

    // Answer preset should still be active after reload
    const answerBtn = page.getByRole('button', { name: 'Answer', exact: true })
    await expect(answerBtn).toHaveClass(/bg-indigo-500/)

    // Restore default (Spoiler)
    await page.getByRole('button', { name: 'Spoiler' }).click()
    await page.getByRole('button', { name: 'Save', exact: true }).click()
    await expect(page.getByText('Unsaved changes')).not.toBeVisible()
  })

  test('preview language switcher changes displayed text', async ({ page }) => {
    await page.goto('/_kanri/components/spoiler')
    await expect(page.locator('.activity-bar')).toBeVisible()

    await page.getByRole('button', { name: 'Label' }).click()

    // Default preview shows English
    const preview = page.locator('.bg-gray-900')
    await expect(preview).toContainText('Spoiler')

    // Switch to Japanese
    await page.locator('select').selectOption('ja')
    await expect(preview).toContainText('ネタバレ')

    // Switch to French
    await page.locator('select').selectOption('fr')
    await expect(preview).toContainText('révéler')
  })

  test('fixture iframe contains sakka-spoiler wrapper', async ({ page }) => {
    await page.goto('/_kanri/components/spoiler')
    await expect(page.locator('.activity-bar')).toBeVisible()

    const iframe = page.locator('iframe')
    await expect(iframe).toBeVisible()
    const src = await iframe.getAttribute('src')
    expect(src).toContain('/api/components/spoiler/fixture')
  })
})

test.describe('Spoiler API', () => {
  const port = process.env.TEST_PORT || '4445'

  test('GET /api/components/spoiler/config returns defaults with new keys', async ({ request }) => {
    const res = await request.get(`http://localhost:${port}/api/components/spoiler/config`)
    expect(res.ok()).toBeTruthy()
    const config = await res.json()
    expect(config.blur_amount).toBe('10')
    // reveal_preset, reveal_icon, reveal_translations exist as keys
    expect(config).toHaveProperty('reveal_preset')
    expect(config).toHaveProperty('reveal_icon')
    expect(config).toHaveProperty('reveal_translations')
  })

  test('PUT /api/components/spoiler/config persists preset and translations', async ({ request }) => {
    const translations = JSON.stringify({ en: 'Custom label', fr: 'Étiquette' })
    const putRes = await request.put(`http://localhost:${port}/api/components/spoiler/config`, {
      data: {
        reveal_preset: 'custom',
        reveal_icon: '🔒',
        reveal_translations: translations,
      },
    })
    expect(putRes.ok()).toBeTruthy()
    const putBody = await putRes.json()
    expect(putBody.reveal_preset).toBe('custom')
    expect(putBody.reveal_icon).toBe('🔒')
    expect(putBody.reveal_translations).toBe(translations)

    // Re-read to confirm
    const getRes = await request.get(`http://localhost:${port}/api/components/spoiler/config`)
    const config = await getRes.json()
    expect(config.reveal_preset).toBe('custom')
    expect(config.reveal_translations).toBe(translations)

    // Restore defaults
    await request.put(`http://localhost:${port}/api/components/spoiler/config`, {
      data: {
        reveal_preset: 'spoiler',
        reveal_icon: '⚠️',
        reveal_translations: '{}',
      },
    })
  })

  test('PUT /api/components/spoiler/config rejects invalid preset', async ({ request }) => {
    const res = await request.put(`http://localhost:${port}/api/components/spoiler/config`, {
      data: { reveal_preset: 'nonexistent' },
    })
    expect(res.ok()).toBeFalsy()
  })

  test('PUT /api/components/spoiler/config rejects invalid translations JSON', async ({ request }) => {
    const res = await request.put(`http://localhost:${port}/api/components/spoiler/config`, {
      data: { reveal_translations: 'not-json' },
    })
    expect(res.ok()).toBeFalsy()
  })

  test('GET /api/components/spoiler/fixture returns HTML with sakka-spoiler', async ({ request }) => {
    const res = await request.get(`http://localhost:${port}/api/components/spoiler/fixture`)
    expect(res.ok()).toBeTruthy()
    const html = await res.text()
    expect(html).toContain('sakka-spoiler')
    expect(html).toContain('sp-btn-label')
    expect(html).toContain('sp-toggle')
  })
})

test.describe('Compare API', () => {
  const port = process.env.TEST_PORT || '4445'

  test('GET /api/components lists compare', async ({ request }) => {
    const res = await request.get(`http://localhost:${port}/api/components`)
    expect(res.ok()).toBeTruthy()
    const components = await res.json()
    const compare = components.find((c: any) => c.name === 'compare')
    expect(compare).toBeTruthy()
    expect(compare.label).toBe('Compare')
  })

  test('GET /api/components/compare/config returns defaults', async ({ request }) => {
    const res = await request.get(`http://localhost:${port}/api/components/compare/config`)
    expect(res.ok()).toBeTruthy()
    const config = await res.json()
    expect(config.handle_color).toBe('#ffffff')
    expect(config.handle_width).toBe('3')
    expect(config.show_labels).toBe('true')
  })

  test('PUT /api/components/compare/config validates and persists', async ({ request }) => {
    // Save a valid config
    const putRes = await request.put(`http://localhost:${port}/api/components/compare/config`, {
      data: { handle_width: '5' },
    })
    expect(putRes.ok()).toBeTruthy()
    const putBody = await putRes.json()
    expect(putBody.handle_width).toBe('5')

    // Re-read to confirm persistence
    const getRes = await request.get(`http://localhost:${port}/api/components/compare/config`)
    const config = await getRes.json()
    expect(config.handle_width).toBe('5')

    // Restore default
    await request.put(`http://localhost:${port}/api/components/compare/config`, {
      data: { handle_width: '3' },
    })
  })

  test('PUT /api/components/compare/config rejects invalid values', async ({ request }) => {
    // Invalid hex color
    const res1 = await request.put(`http://localhost:${port}/api/components/compare/config`, {
      data: { handle_color: 'not-a-color' },
    })
    expect(res1.ok()).toBeFalsy()

    // handle_width out of range
    const res2 = await request.put(`http://localhost:${port}/api/components/compare/config`, {
      data: { handle_width: '99' },
    })
    expect(res2.ok()).toBeFalsy()

    // Unknown key
    const res3 = await request.put(`http://localhost:${port}/api/components/compare/config`, {
      data: { nonexistent_key: 'value' },
    })
    expect(res3.ok()).toBeFalsy()
  })

  test('GET /api/components/compare/fixture returns HTML', async ({ request }) => {
    const res = await request.get(`http://localhost:${port}/api/components/compare/fixture`)
    expect(res.ok()).toBeTruthy()
    const contentType = res.headers()['content-type']
    expect(contentType).toContain('text/html')
    const html = await res.text()
    expect(html).toContain('sakka-compare')
    expect(html).toContain('compare-handle')
    expect(html).toContain('compare-after')
  })
})
