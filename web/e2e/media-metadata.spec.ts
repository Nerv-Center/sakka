/**
 * Media alt text, caption and focal point end to end: each spec acts in the
 * admin UI, then reads the stored or published result back from the API or the
 * public page, not from the screen it just used.
 *
 * Each spec uploads its own image under a unique name and deletes it at the end.
 * The portal specs use their own public blog space (the API cannot delete a
 * space, so it stays on the worker's server).
 */
import { test, expect, type Page } from './fixtures'
import { apiBase, apiFetch, cookie, deleteMedia, png } from './_helpers'
import { addPortalSection, ensureSpace, portalState, publishPortalSections, savePortal } from './_portal'
import { rebuild } from './_build'

interface StoredMetadata {
  alt_text?: string | null
  caption?: string | null
  focal?: { x: number; y: number } | null
  can_edit: boolean
}

const SUFFIX = `${process.pid}-${Date.now()}`
let counter = 0

/** A name that is unique per spec and run, and survives the server's file name rules unchanged. */
function uniqueName(label: string) {
  counter += 1
  return `e2e-meta-${label}-${SUFFIX}-${counter}.png`
}

const metadataUrl = (name: string) => `/media-metadata/${name.split('/').map(encodeURIComponent).join('/')}`

/** A metadata change is refused with 409 while the upload's image variants hold the file; retry for up to 10 s. */
async function putMetadata(name: string, patch: Record<string, unknown>): Promise<StoredMetadata> {
  const deadline = Date.now() + 10_000
  for (;;) {
    const response = await apiFetch(metadataUrl(name), { method: 'PUT', body: JSON.stringify(patch) })
    const text = await response.text()
    if (response.status === 409 && Date.now() < deadline) {
      await new Promise(resolve => setTimeout(resolve, 100))
      continue
    }
    expect(response.status, text).toBe(200)
    return JSON.parse(text) as StoredMetadata
  }
}

async function getMetadata(name: string): Promise<StoredMetadata> {
  const response = await apiFetch(metadataUrl(name))
  const text = await response.text()
  expect(response.status, text).toBe(200)
  return JSON.parse(text) as StoredMetadata
}

/** Upload a PNG at the media root and wait until its background variants no longer hold the file. */
async function uploadImage(name: string, width = 400, height = 300) {
  const form = new FormData()
  form.append('file', new Blob([png(width, height)], { type: 'image/png' }), name)
  // Multipart sets its own Content-Type boundary, so no apiFetch here.
  const response = await fetch(`${apiBase()}/media`, { method: 'POST', headers: { Cookie: cookie() }, body: form })
  if (!response.ok) throw new Error(`upload of ${name} failed: ${response.status} ${await response.text()}`)
  // An empty caption changes nothing and queues no build; it answers 200 once the file is free.
  await putMetadata(name, { caption: '' })
}

async function selectInMediaPage(page: Page, name: string) {
  await page.goto('/_kanri/media')
  await page.locator('.media-card', { hasText: name }).click()
  await expect(page.getByTestId('media-file-details')).toContainText(name)
  // Details open on the Tags tab; alt text and caption are on Description.
  await page.getByTestId('media-file-details').getByRole('tab', { name: 'Description' }).click()
}

const isMetadataSave = (response: { url(): string; request(): { method(): string } }) =>
  response.url().includes('/api/media-metadata/') && response.request().method() === 'PUT'

/** A public blog space of its own, so its published page holds only what the spec put there. */
async function portalSpace(request: Parameters<typeof ensureSpace>[0], label: string) {
  return ensureSpace(request, { name: `Media metadata ${label} ${SUFFIX}`, space_type: 'blog' })
}

test('alt text set in details persists after a reload', async ({ page }) => {
  const name = uniqueName('alt')
  const alt = `A lighthouse at dusk ${SUFFIX}`
  await uploadImage(name)
  try {
    await selectInMediaPage(page, name)
    const field = page.getByTestId('media-alt-text')
    await expect(field).toBeEnabled()
    const saved = page.waitForResponse(isMetadataSave)
    await field.fill(alt)
    await field.blur()
    expect((await saved).ok()).toBe(true)

    await selectInMediaPage(page, name)
    await expect(page.getByTestId('media-alt-text')).toHaveValue(alt)
    expect((await getMetadata(name)).alt_text).toBe(alt)
  } finally {
    await deleteMedia(name)
  }
})

test('focal point picked on the preview persists after a reload', async ({ page }) => {
  const name = uniqueName('focal')
  await uploadImage(name)
  try {
    await selectInMediaPage(page, name)
    const details = page.getByTestId('media-file-details')
    await expect(details.getByText('Not set', { exact: true })).toBeVisible()
    await details.getByRole('button', { name: 'Set', exact: true }).click()

    const image = details.getByTestId('focal-picker-image')
    await expect(image).toBeVisible()
    const box = (await image.boundingBox())!
    expect(box.width).toBeGreaterThan(40)
    await image.click({ position: { x: box.width * 0.25, y: box.height * 0.75 } })
    await expect(details.getByText(/^\d+%, \d+%$/)).toBeVisible()

    const saved = page.waitForResponse(isMetadataSave)
    await details.getByRole('button', { name: 'Done', exact: true }).click()
    expect((await saved).ok()).toBe(true)

    await selectInMediaPage(page, name)
    const row = page.getByTestId('media-file-details').getByText(/^\d+%, \d+%$/)
    await expect(row).toBeVisible()
    const [x, y] = ((await row.textContent()) ?? '').match(/\d+/g)!.map(Number)
    expect(Math.abs(x! - 25)).toBeLessThanOrEqual(1)
    expect(Math.abs(y! - 75)).toBeLessThanOrEqual(1)

    const { focal } = await getMetadata(name)
    expect(focal).not.toBeNull()
    expect(Math.abs(focal!.x - 2500)).toBeLessThanOrEqual(100)
    expect(Math.abs(focal!.y - 7500)).toBeLessThanOrEqual(100)
  } finally {
    await deleteMedia(name)
  }
})

test('gallery image inserted from the picker carries the library alt text after the page is saved and reloaded', async ({ page, request }) => {
  test.setTimeout(120_000)
  const name = uniqueName('gallery')
  const alt = `Library alt for the gallery ${SUFFIX}`
  const caption = `Library caption ${SUFFIX}`
  await uploadImage(name)
  try {
    await putMetadata(name, { alt_text: alt, caption })
    const space = await portalSpace(request, 'insert')

    await page.goto(`/_kanri/s/${space}/portal`)
    await expect(page.getByTestId('save-draft')).toBeEnabled()
    await addPortalSection(page, 'Gallery')

    const images = page.locator('.collection').filter({ has: page.getByRole('heading', { name: 'Images', exact: true }) })
    await images.getByRole('button', { name: 'Add', exact: true }).click()
    await images.getByRole('button', { name: 'Choose image', exact: true }).click()
    await page.locator(`img[alt="${name}"]`).click()
    await expect(images.getByLabel('Alternative text', { exact: true })).toHaveValue(alt)
    await savePortal(page, space)

    await page.reload()
    await page.locator('.desktop-outline .section-name', { hasText: 'Gallery' }).click()
    await expect(page.getByLabel('Alternative text', { exact: true })).toHaveValue(alt)

    const section = (await portalState(request, space)).draft.document.sections.find(s => s.type === 'gallery')
    expect(section, 'a saved gallery section').toBeDefined()
    expect((section as unknown as { images: Record<string, unknown>[] }).images).toEqual([
      expect.objectContaining({ src: name, alt, caption }),
    ])
  } finally {
    await deleteMedia(name)
  }
})

test('a placement with no alt text renders the library alt text on the public page', async ({ page, request }) => {
  test.setTimeout(180_000)
  const name = uniqueName('public')
  const stem = name.replace(/\.png$/, '')
  const alt = `Library alt on the public page ${SUFFIX}`
  await uploadImage(name)
  try {
    const space = await portalSpace(request, 'public')
    await publishPortalSections(request, space, [
      { id: 'photo', name: 'Photo', type: 'gallery', images: [{ src: name }] },
    ])
    await putMetadata(name, { alt_text: alt })
    // The change queues its own build and the response names no build to follow.
    await rebuild(request)

    await page.goto(`/blogs/${space}/`)
    await expect(page.locator(`img[src*="${stem}"]`).first()).toHaveAttribute('alt', alt)
  } finally {
    await deleteMedia(name)
  }
})

test('a decorative placement renders an empty alt on the public page', async ({ page, request }) => {
  test.setTimeout(180_000)
  const name = uniqueName('decorative')
  const stem = name.replace(/\.png$/, '')
  await uploadImage(name)
  try {
    const space = await portalSpace(request, 'decorative')
    await publishPortalSections(request, space, [
      { id: 'photo', name: 'Photo', type: 'gallery', images: [{ src: name, alt: '', alt_decorative: true }] },
    ])
    await putMetadata(name, { alt_text: `Library alt that must not show ${SUFFIX}` })
    await rebuild(request)

    await page.goto(`/blogs/${space}/`)
    const image = page.locator(`img[src*="${stem}"]`).first()
    await expect(image).toBeAttached()
    await expect(image).toHaveAttribute('alt', '')
  } finally {
    await deleteMedia(name)
  }
})
