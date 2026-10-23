import { test, expect, type Page } from './fixtures'

// Field checks in the section page editor that stop a value the page refuses,
// or a button the page leaves out, from going unnoticed. Each test saves the
// draft and reads it back after a reload.

async function createSectionPage(page: Page, slug: string) {
  await page.request.delete(`/api/admin/pages/${slug}`).catch(() => {})
  const created = await page.request.post('/api/admin/pages', { data: { slug, title: 'Field checks', template: 'blank-sections' } })
  expect(created.ok()).toBe(true)
  await page.goto(`/_kanri/admin/pages/${slug}`)
  await expect(page.getByRole('heading', { level: 1, name: 'Field checks' })).toBeVisible()
}

async function addSection(page: Page, type: string) {
  await page.locator('.inspector-head').getByRole('button', { name: 'Add section' }).click()
  await page.getByRole('dialog', { name: 'Add section' }).getByRole('button', { name: type, exact: true }).click()
}

async function saveDraft(page: Page) {
  await page.getByTestId('save-draft').click()
  await expect(page.locator('.page-head [role="status"]')).toHaveText('Unpublished')
}

async function draftSections(page: Page, slug: string) {
  const res = await page.request.get(`/api/admin/pages/${slug}/editor`)
  expect(res.ok()).toBe(true)
  return (await res.json()).draft.document.sections as { band: { background_color: string } }[]
}

const colorField = (page: Page) => page.locator('details.band .color-seed-input input[type="text"]')

async function openBand(page: Page) {
  await page.locator('details.band summary').click()
  await expect(colorField(page)).toBeVisible()
}

test('band background color shows one error for an invalid value and saves a valid one', async ({ page }) => {
  const slug = `e2e-band-color-${Date.now()}`
  await createSectionPage(page, slug)
  try {
    await addSection(page, 'Text')
    await openBand(page)
    const band = page.locator('details.band')
    const error = 'Enter a color such as #3366ff'

    // One error under the field; the draft, preview and save are untouched.
    await colorField(page).fill('light b')
    await colorField(page).press('Tab')
    await expect(band.getByRole('alert')).toHaveText([error])
    await expect(page.getByText(error)).toHaveCount(1)
    await expect(page.locator('.preview-pane [role="alert"]')).toHaveCount(0)
    await saveDraft(page)
    await expect(page.locator('.error-row')).toHaveCount(0)

    // A valid color clears the error and persists.
    await colorField(page).fill('#3366ff')
    await colorField(page).press('Tab')
    await expect(band.getByRole('alert')).toHaveCount(0)
    await saveDraft(page)
    await page.reload()
    await openBand(page)
    await expect(colorField(page)).toHaveValue('#3366ff')
    expect((await draftSections(page, slug))[0]!.band.background_color).toBe('#3366ff')

    // An emptied field removes the color.
    await colorField(page).fill('')
    await colorField(page).press('Tab')
    await saveDraft(page)
    await page.reload()
    await openBand(page)
    await expect(colorField(page)).toHaveValue('')
    expect((await draftSections(page, slug))[0]!.band.background_color).toBe('')
  } finally {
    await page.request.delete(`/api/admin/pages/${slug}`)
  }
})

test('a button with a label and no link is flagged until it gets a link', async ({ page }) => {
  const slug = `e2e-button-link-${Date.now()}`
  await createSectionPage(page, slug)
  try {
    await addSection(page, 'Buttons')
    const collection = page.locator('.collection').filter({ has: page.getByRole('heading', { name: 'Buttons', exact: true }) })
    await collection.getByRole('button', { name: 'Add', exact: true }).click()
    const item = collection.locator('.collection-item')
    const error = 'Enter a link for this button'

    await expect(item.getByRole('alert')).toHaveCount(0)
    await item.getByLabel('Label', { exact: true }).fill('Buy now')
    await expect(item.getByRole('alert')).toHaveText([error])

    await item.getByLabel('URL', { exact: true }).fill('https://example.com/buy')
    await expect(item.getByRole('alert')).toHaveCount(0)

    await saveDraft(page)
    await page.reload()
    const saved = page.locator('.collection-item')
    await expect(saved.getByLabel('Label', { exact: true })).toHaveValue('Buy now')
    await expect(saved.getByLabel('URL', { exact: true })).toHaveValue('https://example.com/buy')
    await expect(saved.getByRole('alert')).toHaveCount(0)
  } finally {
    await page.request.delete(`/api/admin/pages/${slug}`)
  }
})
