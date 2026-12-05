import { test, expect } from './fixtures'
import { apiFetch } from './_helpers'

for (const scope of ['admin', 's/example']) {
  test(`${scope} invitations fit narrow screens and keep the create flow`, async ({ page }, testInfo) => {
    for (const width of [540, 320]) {
      await page.setViewportSize({ width, height: 900 })
      await page.emulateMedia({ colorScheme: width === 540 ? 'dark' : 'light' })
      await page.goto(`/_kanri/${scope}/invitations`)
      await expect(page.getByRole('heading', { name: /^Invitations(?: in .+)?$/ })).toBeVisible()
      const surface = page.getByTestId('invitations-surface')
      const list = page.getByTestId('invitations-list')
      const dialog = page.getByRole('dialog', { name: 'New invitation' })
      await expect(dialog).toHaveCount(0)
      await expect(list.getByRole('tab', { name: /^All/ })).toBeVisible()
      await expect(list.getByPlaceholder('Search…')).toBeInViewport({ ratio: 1 })
      expect(await surface.evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true)
      await page.screenshot({ path: testInfo.outputPath(`invitation-list-${width}.png`) })

      // Cancel closes the dialog and keeps the draft for the next open.
      const newInvitation = page.getByRole('button', { name: 'New invitation', exact: true })
      await newInvitation.click()
      await expect(dialog).toBeInViewport()
      await dialog.getByRole('button', { name: 'More options' }).click()
      await dialog.getByPlaceholder('Welcome!').fill(`Draft at ${width}`)
      await dialog.getByRole('button', { name: 'Cancel', exact: true }).click()
      await expect(dialog).toHaveCount(0)
      await expect(newInvitation).toBeFocused()
      await newInvitation.click()
      await expect(dialog.getByPlaceholder('Welcome!')).toHaveValue(`Draft at ${width}`)

      // Create sits right under the last field.
      await expect(dialog.getByRole('button', { name: 'Create', exact: true })).toBeInViewport({ ratio: 1 })
      const created = page.waitForResponse(r => r.request().method() === 'POST' && r.url().endsWith('/invitations'))
      await dialog.getByRole('button', { name: 'Create', exact: true }).click()
      expect((await created).ok()).toBe(true)
      await expect(dialog.getByText('Invitation created', { exact: true })).toBeVisible()
      expect(await surface.evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true)
      await page.screenshot({ path: testInfo.outputPath(`invitation-${width}.png`) })
      await dialog.getByRole('button', { name: 'Close', exact: true }).last().click()
      await expect(dialog).toHaveCount(0)

      // On a narrow screen the details panel takes the place of the list.
      await list.getByRole('button', { name: 'Details', exact: true }).first().click()
      const panel = page.getByTestId('invitation-panel')
      await expect(panel.getByRole('heading', { name: 'Invitation details' })).toBeVisible()
      await expect(list).not.toBeVisible()
      await expect(panel.getByRole('button', { name: 'Back to invitations' })).toBeInViewport({ ratio: 1 })
      expect(await surface.evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true)
      await page.screenshot({ path: testInfo.outputPath(`invitation-details-${width}.png`) })
      await panel.getByRole('button', { name: 'Back to invitations' }).click()
      await expect(list).toBeVisible()
    }
  })
}

test('invitations show the details beside the list and creation errors in the dialog', async ({ page }) => {
  const email = `beside-${Date.now()}@example.org`
  const seeded = await apiFetch('/admin/invitations', {
    method: 'POST',
    body: JSON.stringify({ role: 'user', identity_type: 'email', identity_value: email, email }),
  })
  expect(seeded.ok).toBe(true)
  // The measured surface has room for both columns at this viewport.
  await page.setViewportSize({ width: 1100, height: 800 })
  await page.goto('/_kanri/admin/invitations')
  const surface = page.getByTestId('invitations-surface')
  expect(await surface.evaluate(el => el.clientWidth)).toBeGreaterThanOrEqual(960)
  const list = page.getByTestId('invitations-list')
  await list.getByRole('button', { name: `Open invitation for ${email}`, exact: true }).click()
  const panel = page.getByTestId('invitation-panel')
  await expect(panel.getByRole('heading', { name: 'Invitation details' })).toBeVisible()
  await expect(panel).toContainText(email)
  await expect(list).toBeVisible()

  await page.route('**/api/admin/invitations', async route => {
    if (route.request().method() === 'POST') {
      await route.fulfill({ status: 503, contentType: 'application/json', body: JSON.stringify({ error: 'Try again later' }) })
    } else await route.continue()
  })
  await page.getByRole('button', { name: 'New invitation', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: 'New invitation' })
  await dialog.getByRole('button', { name: 'Create', exact: true }).click()
  await expect(dialog.getByText('Try again later')).toBeVisible()
  await expect(page.getByTestId('invitations-list').getByText('Try again later')).toHaveCount(0)
})

for (const scope of ['admin', 's/example']) {
  test(`${scope} invitation created in the dialog stays active after a reload and is gone after revoke`, async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 })
    await page.goto(`/_kanri/${scope}/invitations`)
    const email = `invite-${scope.replace('/', '-')}-${Date.now()}@example.org`

    await page.getByRole('button', { name: 'New invitation', exact: true }).click()
    const dialog = page.getByRole('dialog', { name: 'New invitation' })
    await dialog.getByRole('button', { name: 'Email', exact: true }).click()
    await dialog.getByPlaceholder('user@example.com').fill(email)
    const response = page.waitForResponse(r => r.request().method() === 'POST' && r.url().endsWith('/invitations'))
    await dialog.getByRole('button', { name: 'Create', exact: true }).click()
    const created = await (await response).json() as { expires_at: number }
    await expect(dialog.getByText('Invitation created', { exact: true })).toBeVisible()
    const expires = await page.evaluate(seconds => new Intl.DateTimeFormat('en', { day: 'numeric', month: 'short', year: 'numeric' }).format(new Date(seconds * 1000)), created.expires_at)

    // The reload's own page request ends in /invitations too; only the API answer is the list.
    const isListRequest = (r: { request(): { method(): string }; url(): string }) => {
      const path = new URL(r.url()).pathname
      return r.request().method() === 'GET' && path.startsWith('/api/') && path.endsWith('/invitations')
    }
    const listed = page.waitForResponse(isListRequest)
    await page.reload()
    expect((await listed).ok()).toBe(true)
    const list = page.getByTestId('invitations-list')
    await list.getByRole('tab', { name: /^Active/ }).click()
    const row = list.getByRole('row').filter({ hasText: email })
    await expect(row).toBeVisible()
    await expect(row.getByRole('cell').nth(3)).toHaveText('Active')
    await expect(row.getByRole('cell').nth(5)).toHaveText(expires)

    await row.getByRole('button', { name: `Open invitation for ${email}`, exact: true }).click()
    const panel = page.getByTestId('invitation-panel')
    await expect(panel.getByRole('heading', { name: 'Invitation details' })).toBeVisible()
    await expect(panel).toContainText(email)
    const revoked = page.waitForResponse(r => r.request().method() === 'DELETE' && r.url().includes('/invitations/'))
    await panel.getByRole('button', { name: 'Revoke', exact: true }).click()
    const question = page.getByRole('dialog', { name: 'Revoke invitation' })
    await expect(question).toContainText(email)
    await question.getByRole('button', { name: 'Revoke', exact: true }).click()
    expect((await revoked).ok()).toBe(true)
    await expect(panel).toHaveCount(0)

    // Revoking deletes the invitation, so after a reload no tab lists it.
    const relisted = page.waitForResponse(isListRequest)
    await page.reload()
    const after = await (await relisted).json() as { invitations: Array<{ identity_value: string | null }> }
    expect(after.invitations.some(i => i.identity_value === email)).toBe(false)
    for (const tab of ['All', 'Active', 'Used', 'Expired']) {
      await list.getByRole('tab', { name: new RegExp(`^${tab}`) }).click()
      await expect(list.getByRole('row').filter({ hasText: email })).toHaveCount(0)
    }
    const readBack = await apiFetch(scope === 'admin' ? '/admin/invitations?limit=500' : '/spaces/example/invitations')
    expect(readBack.ok).toBe(true)
    const stored = await readBack.json() as { invitations: Array<{ identity_value: string | null }> }
    expect(stored.invitations.some(i => i.identity_value === email)).toBe(false)
  })
}

/** Seed an email invitation through the API; returns its address and token hash. */
async function seedInvitation(prefix: string) {
  const email = `${prefix}-${Date.now()}@example.org`
  const seeded = await apiFetch('/admin/invitations', {
    method: 'POST',
    body: JSON.stringify({ role: 'user', identity_type: 'email', identity_value: email, email }),
  })
  expect(seeded.ok).toBe(true)
  const { token_hash } = await seeded.json() as { token_hash: string }
  return { email, tokenHash: token_hash }
}

async function revokeInvitation(tokenHash: string) {
  const revoked = await apiFetch(`/admin/invitations/${encodeURIComponent(tokenHash)}`, { method: 'DELETE' })
  expect(revoked.ok).toBe(true)
}

test("the invitations list starts at the page title's left edge", async ({ page }) => {
  const { tokenHash } = await seedInvitation('edge')
  try {
    await page.setViewportSize({ width: 1440, height: 900 })
    await page.goto('/_kanri/admin/invitations')
    const title = page.getByRole('heading', { level: 1, name: 'Invitations', exact: true })
    const table = page.getByTestId('invitations-list').getByRole('table')
    await expect(table).toBeVisible()
    const [titleBox, tableBox] = [(await title.boundingBox())!, (await table.boundingBox())!]
    expect(Math.abs(tableBox.x - titleBox.x)).toBeLessThanOrEqual(1)
  } finally {
    await revokeInvitation(tokenHash)
  }
})

// 1280 px leaves the surface 1006 px; 1234 px leaves 960 px, the narrowest that keeps the table.
for (const width of [1280, 1234]) {
  test(`at ${width} px a row opens its details beside the list, and the columns past the panel scroll into view`, async ({ page }) => {
    const { email, tokenHash } = await seedInvitation(`row-${width}`)
    try {
      await page.setViewportSize({ width, height: 800 })
      await page.goto('/_kanri/admin/invitations')
      const list = page.getByTestId('invitations-list')
      const row = list.getByRole('row').filter({ hasText: email })
      await expect(row).toBeVisible()
      await row.getByRole('button', { name: `Open invitation for ${email}`, exact: true }).click()
      const panel = page.getByTestId('invitation-panel')
      await expect(panel.getByRole('heading', { name: 'Invitation details' })).toBeVisible()
      await expect(panel).toContainText(email)
      await expect(list).toBeVisible()
      // Beside the panel the table scrolls sideways inside its own box; the page does not.
      const expires = list.getByRole('columnheader', { name: /Expires/ })
      await expect(expires).not.toBeInViewport()
      // A sideways wheel, as a person scrolls: a script could also move a box that hides its overflow.
      await list.getByRole('table').hover()
      await page.mouse.wheel(600, 0)
      await expect(expires).toBeInViewport()
      expect(await page.locator('.kanri-surface').evaluate(el => el.scrollWidth <= el.clientWidth + 1)).toBe(true)
    } finally {
      await revokeInvitation(tokenHash)
    }
  })
}
