// Taking a space out of private: the dialog about its private files, and what
// a visitor without an account gets afterwards.
import { test, expect, workerServer, type Page, type TestInfo } from './fixtures'
import { apiBase, apiFetch, cookie, png } from './_helpers'

async function privateSpace(name: string, files: string[]): Promise<string> {
  const created = await apiFetch('/spaces', {
    method: 'POST', body: JSON.stringify({ name: `${name} ${Date.now()}`, space_type: 'blog', visibility: 'private' }),
  })
  expect(created.ok, await created.clone().text()).toBe(true)
  const { slug } = await created.json() as { slug: string }
  for (const [index, file] of files.entries()) {
    const form = new FormData()
    form.append('space', slug)
    // Each file gets its own size: identical content is stored once, under the first name.
    form.append('file', new Blob([png(4 + index, 4)], { type: 'image/png' }), file)
    const uploaded = await fetch(`${apiBase()}/media`, { method: 'POST', headers: { Cookie: cookie() }, body: form })
    expect(uploaded.ok, await uploaded.clone().text()).toBe(true)
    // The smaller versions of an upload are made after the answer. Until then
    // the file cannot be switched.
    await expect.poll(async () => (await apiFetch(`/media-visibility/${slug}/${file}`, {
      method: 'PUT', body: JSON.stringify({ is_private: true }),
    })).status).toBe(200)
  }
  return slug
}

/** The status a visitor without an account gets for a file. */
const visit = async (path: string) => (await fetch(`${workerServer().baseURL}/media/${path}`)).status

const stored = async (slug: string) => {
  const settings = await (await apiFetch(`/settings/space/${slug}`)).json() as
    { values: { visibility: string }; private_files: number }
  return [settings.values.visibility, settings.private_files]
}

/** The open dialog in both colour modes, on a wide window and on a phone. */
async function capture(page: Page, testInfo: TestInfo, name: string) {
  const size = page.viewportSize()!
  for (const width of [size.width, 390]) {
    await page.setViewportSize({ width, height: size.height })
    for (const colorScheme of ['light', 'dark'] as const) {
      await page.emulateMedia({ colorScheme })
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true)
      await page.screenshot({ path: testInfo.outputPath(`${name}-${width}-${colorScheme}.png`), animations: 'disabled' })
    }
  }
  await page.setViewportSize(size)
}

test('a space made public shares its private files when asked to', async ({ page }, testInfo) => {
  const slug = await privateSpace('Trip', ['harbour.png', 'market.png'])
  await page.goto(`/_kanri/s/${slug}/settings`)
  const visibility = page.locator('[data-setting-id="visibility"]')
  const option = (name: string) => visibility.getByRole('radio', { name, exact: true })
  const dialog = page.getByRole('dialog', { name: 'Make this space public?' })
  const checkbox = dialog.getByRole('checkbox', { name: 'Make these files public too' })

  await option('Public').click()
  await expect(dialog.getByText('2 files in this space are private.')).toBeVisible()
  await expect(checkbox).not.toBeChecked()
  await expect(checkbox).toHaveAccessibleDescription('Visitors see missing images in posts that use them.')
  await capture(page, testInfo, 'unticked')
  await checkbox.check()
  await dialog.getByRole('button', { name: 'Cancel' }).click()
  await expect(dialog).toHaveCount(0)
  await expect(option('Private')).toBeChecked()
  expect(await stored(slug)).toEqual(['private', 2])

  await option('Public').click()
  await expect(checkbox).not.toBeChecked()
  await dialog.getByText('Make these files public too').click()
  await expect(checkbox).toBeChecked()
  await expect(checkbox).toHaveAccessibleDescription('Anyone with the link can open them, including files no post uses.')
  await capture(page, testInfo, 'ticked')
  expect(await visit(`${slug}/harbour.png`)).toBe(404)
  await dialog.getByRole('button', { name: 'Make public' }).click()
  await expect(dialog).toHaveCount(0)
  await expect(option('Public')).toBeChecked()
  await expect.poll(() => stored(slug)).toEqual(['public', 0])
  expect(await visit(`${slug}/harbour.png`)).toBe(200)
  expect(await visit(`${slug}/market.png`)).toBe(200)
  await page.reload()
  await expect(option('Public')).toBeChecked()
})

test('the file of a space made unlisted stays private while the checkbox is empty', async ({ page }, testInfo) => {
  const slug = await privateSpace('Diary', ['cover.png'])
  await page.goto(`/_kanri/s/${slug}/settings`)
  const visibility = page.locator('[data-setting-id="visibility"]')
  await visibility.getByRole('radio', { name: 'Unlisted', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: 'Make this space unlisted?' })
  await expect(dialog.getByText('1 file in this space is private.')).toBeVisible()
  await expect(dialog.getByRole('checkbox', { name: 'Make this file public too' })).not.toBeChecked()
  await capture(page, testInfo, 'one-file')
  await dialog.getByRole('button', { name: 'Make unlisted' }).click()
  await expect(dialog).toHaveCount(0)
  await expect.poll(() => stored(slug)).toEqual(['unlisted', 1])
  expect(await visit(`${slug}/cover.png`)).toBe(404)
})

test('the page of a space asks the same before it saves', async ({ page }, testInfo) => {
  const slug = await privateSpace('Notes', ['sketch.png', 'draft.png'])
  await page.goto(`/_kanri/admin/spaces/${slug}`)
  await page.locator('select').filter({ has: page.locator('option[value="private"]') }).first().selectOption('public')
  await page.getByRole('button', { name: 'Save', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: 'Make this space public?' })
  await expect(dialog.getByText('2 files in this space are private.')).toBeVisible()
  await capture(page, testInfo, 'space-page')
  expect(await stored(slug)).toEqual(['private', 2])
  await dialog.getByRole('checkbox').check()
  await dialog.getByRole('button', { name: 'Make public' }).click()
  await expect(dialog).toHaveCount(0)
  await expect.poll(() => stored(slug)).toEqual(['public', 0])
  expect(await visit(`${slug}/sketch.png`)).toBe(200)
})
