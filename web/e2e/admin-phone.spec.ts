import { test, expect } from './fixtures'
import { deleteMedia, noisePng } from './_helpers'
import { createRecordPost, deleteRecordPost, publishAndWait, saveDraft } from './support/post-documents-api'
import { expectFitsPhone, expectNoSidewaysScroll, PHONE } from './support/phone'
import type { PostDocumentState } from '../src/editor/visual/save-flight'

test.use({ viewport: PHONE })

test('the Posts list status badges stay inside their row on a phone', async ({ page }) => {
  const title = `Gate rota ${Date.now()}`
  const created = await createRecordPost(page, { space: 'example', category: 'general', title, body: 'Two guards from 22:00.' })
  const post = await saveDraft(page, await publishAndWait(page, created), 'Three guards from 22:00.')
  try {
    await page.goto('/_kanri/posts')
    const row = page.getByRole('row').filter({ hasText: title })
    const cell = row.locator('.status-cell')
    const badges = [cell.locator('.badge--published'), cell.locator('.badge--warning', { hasText: 'Changes not published' })]
    await expect(badges[1]!).toBeVisible()
    await expect(cell.getByRole('button')).toHaveCount(0)
    // The row is wider than the column the badges sit in, so each badge is measured against its own cell.
    for (const badge of badges) {
      const inside = await cell.evaluate((outerCell, inner) => {
        const outer = outerCell.getBoundingClientRect(), box = inner!.getBoundingClientRect()
        return box.left >= outer.left && box.right <= outer.right
      }, await badge.elementHandle())
      expect.soft(inside, `${await badge.textContent()} reaches past its cell`).toBe(true)
    }
    await expectFitsPhone(page, { bounds: badges })
  } finally { await deleteRecordPost(page, post) }
})

test('the media usage controls are tappable on a phone', async ({ page }) => {
  const suffix = `${Date.now()}-${process.pid}`
  const used = `phone-used-${suffix}.png`, unused = `phone-unused-${suffix}.png`
  await page.goto('/_kanri/media')
  await expect(page.getByText('Loading media...')).toHaveCount(0)
  const posts: PostDocumentState[] = []
  try {
    // Uploaded inside the try, so a failed check after the upload still deletes both files.
    await page.getByRole('button', { name: 'Upload' }).click()
    const uploaded = page.waitForResponse(r => r.url().includes('/api/media') && r.request().method() === 'POST')
    await page.locator('input[type="file"]').setInputFiles([used, unused].map(name => ({ name, mimeType: 'image/png', buffer: noisePng(4) })))
    const uploadResponse = await uploaded
    expect(uploadResponse.ok()).toBe(true)
    await expect(uploadResponse.json()).resolves.toMatchObject([{ name: used }, { name: unused }])
    // Three posts use the image, so its card shows the "Used in 3 posts" button instead of links.
    for (const name of ['north', 'south', 'east']) {
      posts.push(await createRecordPost(page, { space: 'example', category: 'general', title: `Yard lights ${name} ${suffix}`, body: `#import "sakka.typ": media\n\n#media("${used}")\n` }))
    }
    await page.reload()
    const usedCard = page.locator('.media-card').filter({ hasText: used })
    await expect(page.locator('.media-card').filter({ hasText: unused }).getByTestId('media-used')).toHaveText('Not used')
    await expectFitsPhone(page, { tap: [
      page.getByTestId('media-post-filter').getByRole('button', { name: 'Post All posts' }),
      page.getByRole('button', { name: /^Not used/ }),
      usedCard.getByRole('button', { name: 'Used in 3 posts' }),
    ] })
  } finally {
    for (const post of posts) await deleteRecordPost(page, post)
    await deleteMedia(used)
    await deleteMedia(unused)
  }
})

test('Your settings does not scroll sideways, and the paste choice is tappable, on a phone', async ({ page }) => {
  await page.goto('/_kanri/settings/editor?section=profile')
  await expect(page.getByRole('heading', { name: 'Profile', level: 1, exact: true })).toBeVisible()
  await expectNoSidewaysScroll(page)
  await page.goto('/_kanri/settings/editor?section=editor')
  await expect(page.getByRole('heading', { name: 'Editor', level: 1, exact: true })).toBeVisible()
  await expectFitsPhone(page, { tap: [page.getByRole('radiogroup', { name: 'Ctrl+V pastes' }).getByRole('radio')] })
})

test('the menu replaces the rail and tabs, every row is tappable, and choosing Trash closes it', async ({ page }) => {
  await page.goto('/_kanri/admin/dashboard')
  const button = page.getByTestId('kanri-menu-button')
  await expect(button).toBeVisible()
  await expect(page.locator('.kanri-rail')).toHaveCount(0)
  await expect(page.locator('.kanri-tabs')).toHaveCount(0)
  await button.click()
  const menu = page.getByRole('dialog', { name: 'Menu' })
  await expect(menu).toBeVisible()
  await expectFitsPhone(page, 'body')
  await menu.getByTestId('kanri-menu-view-trash').click()
  await expect(page).toHaveURL(/\/_kanri\/admin\/trash$/)
  await expect(menu).toHaveCount(0)
  await expect(button).toBeFocused()
  await expectNoSidewaysScroll(page)
})

test('Escape closes the menu and returns focus to its button', async ({ page }) => {
  await page.goto('/_kanri/admin/dashboard')
  const button = page.getByTestId('kanri-menu-button')
  await button.click()
  await expect(page.getByRole('dialog', { name: 'Menu' })).toBeVisible()
  await page.keyboard.press('Escape')
  await expect(page.getByRole('dialog', { name: 'Menu' })).toHaveCount(0)
  await expect(button).toBeFocused()
})

test('tapping the dimmed page beside the menu closes it', async ({ page }) => {
  await page.goto('/_kanri/admin/dashboard')
  await page.getByTestId('kanri-menu-button').click()
  await expect(page.getByRole('dialog', { name: 'Menu' })).toBeVisible()
  await page.mouse.click(370, 400)
  await expect(page.getByRole('dialog', { name: 'Menu' })).toHaveCount(0)
  await expect(page.getByTestId('kanri-menu-button')).toBeFocused()
})

test('the menu switches the admin theme and stays open', async ({ page, request }) => {
  // The saved mode wins over the system scheme on load, and other specs on this
  // server change it: start from auto and put the saved value back after.
  const settings = await request.get('/api/settings/user')
  expect(settings.ok()).toBe(true)
  const before = (await settings.json()).values['admin-theme-mode'] ?? 'auto'
  expect((await request.patch('/api/settings/user', { data: { 'admin-theme-mode': 'auto' } })).ok()).toBe(true)
  try {
    // In auto mode a dark system scheme shows the dark theme, so the next mode, light, changes the page.
    await page.emulateMedia({ colorScheme: 'dark' })
    await page.goto('/_kanri/admin/dashboard')
    const html = page.locator('html')
    await expect(html).toHaveAttribute('data-admin-theme', 'dark')
    await page.getByTestId('kanri-menu-button').click()
    const menu = page.getByRole('dialog', { name: 'Menu' })
    const theme = menu.getByTestId('kanri-menu-theme')
    const label = await theme.textContent()
    // Waited for, so the restore below cannot land before the page's own save.
    const saved = page.waitForResponse(r => r.url().includes('/api/settings/user') && r.request().method() === 'PATCH')
    await theme.click()
    await expect(html).toHaveAttribute('data-admin-theme', 'light')
    await expect(menu).toBeVisible()
    await expect(theme).not.toHaveText(label!)
    expect((await saved).ok()).toBe(true)
  } finally {
    expect((await request.patch('/api/settings/user', { data: { 'admin-theme-mode': before } })).ok()).toBe(true)
  }
})

test('a space created from the menu is reached through the menu', async ({ page }) => {
  await page.goto('/_kanri/admin/dashboard')
  const button = page.getByTestId('kanri-menu-button')
  const picker = page.getByTestId('kanri-space-picker')
  await button.click()
  await page.getByRole('dialog', { name: 'Menu' }).getByTestId('kanri-menu-scope').click()
  await picker.getByTestId('picker-new-space').click()
  await expect(page).toHaveURL(/admin\/spaces\?create=space$/)
  const name = page.getByRole('textbox', { name: 'Name', exact: true })
  await expect(name).toBeFocused()
  const newName = `Phone space ${Date.now()}`
  await name.fill(newName)
  const created = page.waitForResponse(r => r.url().endsWith('/api/spaces') && r.request().method() === 'POST')
  await page.getByRole('button', { name: 'Create', exact: true }).click()
  const response = await created
  expect(response.ok(), await response.text()).toBe(true)
  const space = await response.json()
  await expect(page).toHaveURL(/admin\/spaces$/)

  await button.click()
  await page.getByRole('dialog', { name: 'Menu' }).getByTestId('kanri-menu-scope').click()
  await picker.getByRole('combobox', { name: 'Search spaces…' }).fill(newName)
  await picker.getByRole('option').filter({ hasText: newName }).click()
  await expect(page).toHaveURL(new RegExp(`/s/${space.slug}/overview$`))
  await expect(page.locator('.kanri-ctx-title')).toHaveText(newName)
  await button.click()
  await expect(page.getByRole('dialog', { name: 'Menu' }).getByTestId('kanri-menu-scope')).toContainText(newName)
})
