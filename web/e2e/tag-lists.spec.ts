/**
 * Media tag lists end to end: offering and adding a list, creating, merging and
 * deleting tags in the list editor, deleting a list, removing a list from a
 * space and adding it back, and adding tags and a Rating in a file's details.
 * Each spec sets up through the API what it does not act on, acts in the admin
 * UI, then reads the result back after a reload, once from the API and once on
 * screen.
 *
 * Specs in one worker share its server, so every list, tag and file name carries
 * the run's suffix. Each spec deletes the files it uploaded and the lists it
 * created in `finally`; a list that is already gone answers 404, which counts as
 * deleted.
 */
import { test, expect, type Locator, type Page } from './fixtures'
import { apiBase, apiFetch, cookie, deleteMedia, png } from './_helpers'

const SPACE = 'example'

const SUFFIX = `${process.pid}-${Date.now()}`
let counter = 0

/** Names that are unique per spec and run; file names pass the server's file name rules unchanged. */
const listName = (label: string) => `E2E list ${label} ${SUFFIX}-${++counter}`
const tagName = (label: string) => `e2e-tag-${label}-${SUFFIX}-${++counter}`
const fileName = (label: string) => `e2e-tags-${label}-${SUFFIX}-${++counter}.png`

const escapeRegExp = (text: string) => text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')

// ── API ─────────────────────────────────────────────────────────────────────

interface SpaceListRow { id: number; name: string }
interface SpaceTagLists { lists: SpaceListRow[]; offered: SpaceListRow[] }
interface EditorList { id: number; name: string; offered_to_all: boolean; kinds: { id: number; name: string }[] }
interface TagPage { total: number; tags: { id: number; name: string; media_items: number }[] }
interface FileTags {
  tags: { id: number; list: number; name: string }[]
  rating: number | null
  rating_options: { id: number; name: string }[]
  can_edit: boolean
}

/** The editor routes of a list: an instance list when `owner` is null, else a list `owner` owns. */
const listsRoot = (owner: string | null) => owner === null ? '/admin/tag-lists' : `/settings/space/${owner}/tag-lists`
const SPACE_LISTS = listsRoot(SPACE)

async function getJson<T>(path: string): Promise<T> {
  const response = await apiFetch(path)
  const text = await response.text()
  expect(response.status, `GET ${path}: ${text}`).toBe(200)
  return JSON.parse(text) as T
}

async function send<T>(method: string, path: string, body?: unknown): Promise<T> {
  const response = await apiFetch(path, { method, body: body === undefined ? undefined : JSON.stringify(body) })
  const text = await response.text()
  expect(response.ok, `${method} ${path}: ${response.status} ${text}`).toBe(true)
  return JSON.parse(text) as T
}

async function createList(owner: string | null, name: string): Promise<number> {
  return (await send<{ id: number }>('POST', listsRoot(owner), { name })).id
}

/** Delete a list; 404 means it is already gone. */
async function deleteList(owner: string | null, list: number) {
  const response = await apiFetch(`${listsRoot(owner)}/${list}`, { method: 'DELETE' })
  if (!response.ok && response.status !== 404) {
    throw new Error(`deleteList(${list}) failed: ${response.status} ${await response.text()}`)
  }
}

/** Create a tag of the list's first kind; a new list has one, General. */
async function createTag(owner: string | null, list: number, name: string): Promise<number> {
  const { kinds } = await getJson<EditorList>(`${listsRoot(owner)}/${list}`)
  expect(kinds.length).toBeGreaterThan(0)
  return (await send<{ id: number }>('POST', `${listsRoot(owner)}/${list}/tags`, { name, kind: kinds[0]!.id })).id
}

async function findTag(owner: string | null, list: number, name: string) {
  const page = await getJson<TagPage>(`${listsRoot(owner)}/${list}/tags?q=${encodeURIComponent(name)}`)
  return page.tags.find(tag => tag.name === name)
}

const encodePath = (stored: string) => stored.split('/').map(encodeURIComponent).join('/')
const tagsUrl = (stored: string) => `/media-tags/${encodePath(stored)}`

/** A write to a file is refused with 409 while the upload's image variants hold it; retry for up to 10 s. */
async function writeWhenFree(path: string, init: RequestInit): Promise<void> {
  const deadline = Date.now() + 10_000
  for (;;) {
    const response = await apiFetch(path, init)
    const text = await response.text()
    if (response.status === 409 && Date.now() < deadline) {
      await new Promise(resolve => setTimeout(resolve, 100))
      continue
    }
    expect(response.status, `${init.method} ${path}: ${text}`).toBe(200)
    return
  }
}

/** Upload a PNG into the space and wait until its background variants no longer hold the file. */
async function uploadToSpace(label: string): Promise<string> {
  const name = fileName(label)
  const form = new FormData()
  form.append('space', SPACE)
  form.append('file', new Blob([png(40, 30)], { type: 'image/png' }), name)
  // Multipart sets its own Content-Type boundary, so no apiFetch here.
  const response = await fetch(`${apiBase()}/media`, { method: 'POST', headers: { Cookie: cookie() }, body: form })
  if (!response.ok) throw new Error(`upload of ${name} failed: ${response.status} ${await response.text()}`)
  const stored = `${SPACE}/${name}`
  // An empty caption changes nothing; it answers 200 once the file is free.
  await writeWhenFree(`/media-metadata/${encodePath(stored)}`, { method: 'PUT', body: JSON.stringify({ caption: '' }) })
  return stored
}

async function tagFile(stored: string, add: number[]) {
  await writeWhenFree(tagsUrl(stored), { method: 'PUT', body: JSON.stringify({ add, remove: [] }) })
}

const fileTags = (stored: string) => getJson<FileTags>(tagsUrl(stored))
const fileTagIds = async (stored: string) => (await fileTags(stored)).tags.map(tag => tag.id)

// ── UI ──────────────────────────────────────────────────────────────────────

type Call = { url(): string; request(): { method(): string } }
/** A response to `method` on the API path `path`, such as `/admin/tag-lists/4`. */
const isCall = (method: string, path: string) => (response: Call) =>
  response.request().method() === method && new URL(response.url()).pathname === `/api${path}`
const isTagsSave = (response: Call) =>
  response.request().method() === 'PUT' && new URL(response.url()).pathname.startsWith('/api/media-tags/')

// OptionSelect's trigger gets role combobox from mood-web, named by "Rating" and the chosen label together.
const ratingSelect = (tab: Locator) => tab.getByRole('combobox', { name: /^Rating\b/ })
const chip = (tab: Locator, name: string) => tab.getByTestId('media-tag-chip').filter({ hasText: name })

/**
 * Select the file on the media page and open its Tags tab. `navigate: false`
 * stays on the page already open, as after a reload.
 */
async function openFileTags(page: Page, stored: string, { navigate = true } = {}) {
  const name = stored.slice(stored.lastIndexOf('/') + 1)
  if (navigate) await page.goto('/_kanri/media')
  await page.locator('.media-card', { hasText: name }).click()
  const details = page.getByTestId('media-file-details')
  await expect(details).toContainText(name)
  await details.getByRole('tab', { name: 'Tags', exact: true }).click()
  const tab = details.getByTestId('media-tags-tab')
  // The Rating select shows once the file's tags are loaded.
  await expect(ratingSelect(tab)).toBeVisible()
  return tab
}

/** Open a list the space owns in its editor and wait until the list has loaded. */
async function openSpaceEditor(page: Page, list: number, name: string) {
  await page.goto(`/_kanri/s/${SPACE}/media-tags/${list}`)
  const editor = page.getByTestId('tag-list-editor')
  await expect(editor.getByRole('heading', { name, exact: true })).toBeVisible()
  return editor
}

// ── Specs ───────────────────────────────────────────────────────────────────

test('instance list offered and added by a space', async ({ page }) => {
  const name = listName('offered')
  const list = await createList(null, name)
  try {
    await page.goto(`/_kanri/admin/settings/tag-lists/${list}`)
    const editor = page.getByTestId('tag-list-editor')
    await expect(editor.getByRole('heading', { name, exact: true })).toBeVisible()
    await editor.getByRole('tab', { name: 'Spaces', exact: true }).click()
    const offerAll = editor.getByRole('switch', { name: 'Offer to all spaces' })
    await expect(offerAll).toHaveAttribute('aria-checked', 'false')
    const offered = page.waitForResponse(isCall('PUT', `/admin/tag-lists/${list}/offered-to-all`))
    await offerAll.click()
    expect((await offered).ok()).toBe(true)
    await expect(offerAll).toHaveAttribute('aria-checked', 'true')

    await page.goto(`/_kanri/s/${SPACE}/media-tags`)
    const offeredRow = page.getByTestId('offered-list-row').filter({ hasText: name })
    const added = page.waitForResponse(isCall('POST', `${SPACE_LISTS}/${list}/attachment`))
    await offeredRow.getByRole('button', { name: `Add ${name}`, exact: true }).click()
    expect((await added).ok()).toBe(true)

    await page.reload()
    await expect(page.getByTestId('space-list-row').filter({ hasText: name })).toBeVisible()
    await expect(offeredRow).toHaveCount(0)
    expect((await getJson<EditorList>(`/admin/tag-lists/${list}`)).offered_to_all).toBe(true)
    const lists = await getJson<SpaceTagLists>(SPACE_LISTS)
    expect(lists.lists.map(row => row.id)).toContain(list)
    expect(lists.offered.map(row => row.id)).not.toContain(list)
  } finally {
    await deleteList(null, list)
  }
})

test('tag created in the editor and applied in media details', async ({ page }) => {
  const name = listName('create')
  const tag = tagName('created')
  const list = await createList(SPACE, name)
  let stored: string | undefined
  try {
    const editor = await openSpaceEditor(page, list, name)
    await editor.getByRole('tab', { name: /^Tags\b/ }).click()
    await editor.getByRole('button', { name: 'New tag', exact: true }).click()
    const dialog = page.getByRole('dialog', { name: 'New tag', exact: true })
    await dialog.getByRole('textbox', { name: 'Name', exact: true }).fill(tag)
    const created = page.waitForResponse(isCall('POST', `${SPACE_LISTS}/${list}/tags`))
    await dialog.getByRole('button', { name: 'Create tag', exact: true }).click()
    expect((await created).ok()).toBe(true)
    await expect(dialog).toHaveCount(0)
    await expect(editor.getByRole('button', { name: `Edit tag ${tag}`, exact: true })).toBeVisible()
    const tagId = (await findTag(SPACE, list, tag))?.id
    expect(tagId).toBeDefined()

    stored = await uploadToSpace('apply')
    const tab = await openFileTags(page, stored)
    await tab.getByRole('combobox', { name: 'Add tag', exact: true }).fill(tag)
    const option = page.getByTestId('tag-option').filter({ hasText: tag })
    await expect(option).toBeVisible()
    const saved = page.waitForResponse(isTagsSave)
    await option.click()
    expect((await saved).ok()).toBe(true)

    await page.reload()
    const reloaded = await openFileTags(page, stored, { navigate: false })
    await expect(chip(reloaded, tag)).toBeVisible()
    expect(await fileTagIds(stored)).toContain(tagId)
  } finally {
    if (stored) await deleteMedia(stored)
    await deleteList(SPACE, list)
  }
})

test('rating set in details', async ({ page }) => {
  const stored = await uploadToSpace('rating')
  try {
    const before = await fileTags(stored)
    expect(before.rating).toBeNull()
    expect(before.rating_options.length).toBeGreaterThan(0)
    const choice = before.rating_options[0]!

    const tab = await openFileTags(page, stored)
    await ratingSelect(tab).click()
    const saved = page.waitForResponse(isTagsSave)
    await page.getByRole('option', { name: choice.name, exact: true }).click()
    expect((await saved).ok()).toBe(true)

    await page.reload()
    const reloaded = await openFileTags(page, stored, { navigate: false })
    await expect(ratingSelect(reloaded)).toContainText(choice.name)
    expect((await fileTags(stored)).rating).toBe(choice.id)
  } finally {
    await deleteMedia(stored)
  }
})

test('merge keeps the file tagged with the remaining tag', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 })
  const name = listName('merge')
  const nameA = tagName('a')
  const nameB = tagName('b')
  const list = await createList(SPACE, name)
  let stored: string | undefined
  try {
    const tagA = await createTag(SPACE, list, nameA)
    const tagB = await createTag(SPACE, list, nameB)
    for (const label of ['c', 'd', 'e', 'f', 'g', 'h', 'i']) {
      await createTag(SPACE, list, tagName(label))
    }
    stored = await uploadToSpace('merge')
    await tagFile(stored, [tagA])

    const editor = await openSpaceEditor(page, list, name)
    await editor.getByRole('button', { name: `Merge ${nameA}`, exact: true }).click()
    const dialog = page.getByRole('dialog', { name: `Merge "${nameA}" into another tag`, exact: true })
    const picker = dialog.getByRole('button', { name: 'Merge into', exact: true })
    const search = dialog.getByRole('combobox', { name: 'Merge into', exact: true })
    await picker.click()
    await expect(dialog.getByRole('option')).toHaveCount(8)
    await expect.poll(() => dialog.evaluate(element => {
      const panel = element.querySelector('.select-dropdown')
      const footer = element.querySelector('[data-testid="merge-confirm"]')?.parentElement
      if (!panel || !footer) return null
      const bounds = element.getBoundingClientRect()
      const menu = panel.getBoundingClientRect()
      const actions = footer.getBoundingClientRect()
      return {
        panelFits: menu.top >= bounds.top && menu.bottom <= bounds.bottom,
        footerFitsBelow: actions.top >= menu.bottom && actions.bottom <= bounds.bottom,
        panelBottomHittable: panel.contains(document.elementFromPoint(menu.left + menu.width / 2, menu.bottom - 8)),
      }
    })).toEqual({ panelFits: true, footerFitsBelow: true, panelBottomHittable: true })

    await expect(search).toBeFocused()
    await page.keyboard.press('Escape')
    await expect(dialog).toBeVisible()
    await expect(picker).toBeFocused()
    await expect(picker).toHaveAttribute('aria-expanded', 'false')
    await expect(search).toHaveCount(0)
    await picker.click()
    await search.fill(nameB)
    await dialog.getByRole('option').filter({ hasText: nameB }).click()
    await expect(dialog.getByTestId('merge-summary')).toContainText(nameB)
    const merged = page.waitForResponse(isCall('POST', `${SPACE_LISTS}/${list}/tags/${tagA}/merge`))
    await dialog.getByRole('button', { name: 'Merge', exact: true }).click()
    expect((await merged).ok()).toBe(true)
    await expect(dialog).toHaveCount(0)

    await page.reload()
    await expect(editor.getByRole('button', { name: `Edit tag ${nameB}`, exact: true })).toBeVisible()
    await expect(editor.getByRole('button', { name: `Edit tag ${nameA}`, exact: true })).toHaveCount(0)
    const ids = await fileTagIds(stored)
    expect(ids).toContain(tagB)
    expect(ids).not.toContain(tagA)
    const tab = await openFileTags(page, stored)
    await expect(chip(tab, nameB)).toBeVisible()
    await expect(chip(tab, nameA)).toHaveCount(0)
  } finally {
    if (stored) await deleteMedia(stored)
    await deleteList(SPACE, list)
  }
})

test('deleting a tag removes it from the file', async ({ page }) => {
  const name = listName('delete-tag')
  const tag = tagName('gone')
  const list = await createList(SPACE, name)
  let stored: string | undefined
  try {
    const tagId = await createTag(SPACE, list, tag)
    stored = await uploadToSpace('delete-tag')
    await tagFile(stored, [tagId])

    const editor = await openSpaceEditor(page, list, name)
    await editor.getByRole('button', { name: `Edit tag ${tag}`, exact: true }).click()
    const editDialog = page.getByRole('dialog', { name: 'Edit tag', exact: true })
    await editDialog.getByRole('button', { name: 'Delete tag', exact: true }).click()
    const confirm = page.getByRole('dialog', { name: `Delete the tag "${tag}"?`, exact: true })
    const deleted = page.waitForResponse(isCall('DELETE', `${SPACE_LISTS}/${list}/tags/${tagId}`))
    await confirm.getByRole('button', { name: 'Delete tag', exact: true }).click()
    expect((await deleted).ok()).toBe(true)
    await expect(confirm).toHaveCount(0)

    await page.reload()
    await expect(editor.getByText('No tags.', { exact: true })).toBeVisible()
    expect(await fileTagIds(stored)).not.toContain(tagId)
    const tab = await openFileTags(page, stored)
    await expect(chip(tab, tag)).toHaveCount(0)
  } finally {
    if (stored) await deleteMedia(stored)
    await deleteList(SPACE, list)
  }
})

test('deleting a list removes its tags from the file', async ({ page }) => {
  const name = listName('delete-list')
  const tag = tagName('in-list')
  const list = await createList(SPACE, name)
  let stored: string | undefined
  try {
    const tagId = await createTag(SPACE, list, tag)
    stored = await uploadToSpace('delete-list')
    await tagFile(stored, [tagId])

    const editor = await openSpaceEditor(page, list, name)
    await editor.getByRole('button', { name: 'Delete list', exact: true }).click()
    const confirm = page.getByRole('dialog', { name: `Delete the list "${name}"?`, exact: true })
    const deleted = page.waitForResponse(isCall('DELETE', `${SPACE_LISTS}/${list}`))
    await confirm.getByRole('button', { name: 'Delete list', exact: true }).click()
    expect((await deleted).ok()).toBe(true)
    await expect(page).toHaveURL(new RegExp(`/s/${SPACE}/media-tags$`))

    await page.reload()
    await expect(page.getByRole('heading', { name: 'Lists in this space', exact: true })).toBeVisible()
    await expect(page.getByTestId('space-list-row').filter({ hasText: name })).toHaveCount(0)
    expect((await apiFetch(`${SPACE_LISTS}/${list}`)).status).toBe(404)
    const after = await fileTags(stored)
    expect(after.tags.map(t => t.id)).not.toContain(tagId)
    expect(after.tags.filter(t => t.list === list)).toEqual([])
    const tab = await openFileTags(page, stored)
    await expect(chip(tab, tag)).toHaveCount(0)
  } finally {
    if (stored) await deleteMedia(stored)
    await deleteList(SPACE, list)
  }
})

test('removing a list hides its tags and adding it back shows them', async ({ page }) => {
  const name = listName('remove')
  const tag = tagName('hidden')
  const list = await createList(null, name)
  let stored: string | undefined
  try {
    await send('POST', `/admin/tag-lists/${list}/offers/${SPACE}`)
    await send('POST', `${SPACE_LISTS}/${list}/attachment`)
    const tagId = await createTag(null, list, tag)
    stored = await uploadToSpace('remove')
    await tagFile(stored, [tagId])
    expect(await fileTagIds(stored)).toContain(tagId)

    // Remove the list from the space.
    await page.goto(`/_kanri/s/${SPACE}/media-tags`)
    const usedRow = page.getByTestId('space-list-row').filter({ hasText: name })
    const offeredRow = page.getByTestId('offered-list-row').filter({ hasText: name })
    await usedRow.getByRole('button', { name: `Remove ${name}`, exact: true }).click()
    const confirm = page.getByRole('dialog', { name: new RegExp(`^Remove "${escapeRegExp(name)}" from `) })
    const removed = page.waitForResponse(isCall('DELETE', `${SPACE_LISTS}/${list}/attachment`))
    await confirm.getByRole('button', { name: 'Remove', exact: true }).click()
    expect((await removed).ok()).toBe(true)

    await page.reload()
    await expect(offeredRow).toBeVisible()
    await expect(usedRow).toHaveCount(0)
    expect(await fileTagIds(stored)).not.toContain(tagId)
    let tab = await openFileTags(page, stored)
    await expect(chip(tab, tag)).toHaveCount(0)

    // Add it back.
    await page.goto(`/_kanri/s/${SPACE}/media-tags`)
    const added = page.waitForResponse(isCall('POST', `${SPACE_LISTS}/${list}/attachment`))
    await offeredRow.getByRole('button', { name: `Add ${name}`, exact: true }).click()
    expect((await added).ok()).toBe(true)

    await page.reload()
    await expect(usedRow).toBeVisible()
    expect(await fileTagIds(stored)).toContain(tagId)
    tab = await openFileTags(page, stored)
    await expect(chip(tab, tag)).toBeVisible()
  } finally {
    if (stored) await deleteMedia(stored)
    await deleteList(null, list)
  }
})
