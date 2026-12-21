import { test, expect, type Page } from './fixtures'
import { ensureNotesSpace, seedPost, deletePost, purgePost } from './_helpers'
import { addPortalSection } from './_portal'

// Shortcuts that must not act behind a modal dialog (the launchers, the
// editor's Escape) leave their keys to it; the editor's Ctrl+S still saves
// from inside one.

test('the card style dialog closes on Escape and keeps Ctrl+K to itself', async ({ page }) => {
  await page.goto('/_kanri/admin/portal')
  await expect(page.getByTestId('save-draft')).toBeEnabled()
  await addPortalSection(page, 'Spaces')
  const trigger = page.locator('.section-settings').getByTestId('card-style-trigger')
  await trigger.click()

  const dialog = page.getByRole('dialog', { name: 'Card style' })
  await expect(dialog).toBeVisible()
  for (const key of ['Control+k', '/']) {
    await page.keyboard.press(key)
    await expect(page.getByRole('dialog')).toHaveCount(1)
  }
  await expect(dialog).toBeVisible()

  await page.keyboard.press('Escape')
  await expect(dialog).toHaveCount(0)
  await expect(trigger).toBeFocused()
})

const SPACE = 'editor-dialog-e2e'
const CATEGORY = 'general'
const SLUG = 'editor-dialog-note'

async function openNoteInfo(page: Page) {
  await page.getByTestId('left-rail-rail').click()
  const section = page.getByTestId('meta-section-note-info')
  await expect(section).toBeVisible({ timeout: 5_000 })
  if (!(await page.getByTestId('meta-note-info-body').isVisible())) {
    await section.getByRole('button').first().click()
  }
}

test.describe('post editor dialog', () => {
  test.beforeAll(async () => {
    await ensureNotesSpace(SPACE, 'Editor Dialog E2E')
    await seedPost(SLUG, 'Editor Dialog Note', { space: SPACE, category: CATEGORY, body: '= Editor Dialog Note\n\nSome text.\n' })
  })
  test.afterAll(async () => {
    await deletePost(SLUG, { space: SPACE, category: CATEGORY })
  })

  test('Ctrl+S and Ctrl+Shift+P work in the licence dialog; Escape closes only the dialog', async ({ page }) => {
    // Push the typing-pause save out of reach, so a save can only come from Ctrl+S.
    // A pinned meta rail on the right wires its licence link to the License dialog.
    await page.addInitScript(() => {
      localStorage.setItem('sakka-editor-autosave-interval', '600000')
      localStorage.setItem('sakka-sidebar-mode', 'pinned')
      localStorage.setItem('sakka-sidebar-side', 'right')
    })
    const editorUrl = `/_kanri/write/${SPACE}/${CATEGORY}/${SLUG}`
    await page.goto(editorUrl)
    const editor = page.locator('.cm-content')
    await expect(editor).toBeVisible({ timeout: 10_000 })
    await editor.click()
    await page.keyboard.press('Control+End')
    await editor.pressSequentially(' edit', { delay: 10 })

    await openNoteInfo(page)
    await page.getByTestId('note-info-license').click()
    const dialog = page.getByRole('dialog', { name: 'License' })
    await expect(dialog).toBeVisible()

    const saved = page.waitForResponse(r =>
      r.url().includes(`/posts/${SLUG}`) && r.request().method() === 'PUT' && r.status() === 200)
    await page.keyboard.press('Control+s')
    await saved
    await expect(dialog).toBeVisible()
    expect(new URL(page.url()).pathname).toBe(editorUrl)

    // Ctrl+Shift+P still reaches the editor and opens the preview behind the dialog.
    await page.keyboard.press('Control+Shift+p')
    const preview = page.getByText('Preview', { exact: true }).first()
    await expect(preview).toBeVisible({ timeout: 10_000 })
    await expect(dialog).toBeVisible()

    await page.keyboard.press('Control+k')
    await expect(page.getByPlaceholder('Search notes, commands, spaces… ( # for tag )')).toHaveCount(0)
    await expect(page.getByRole('dialog')).toHaveCount(1)

    await page.keyboard.press('Escape')
    await expect(dialog).toHaveCount(0)
    await expect(preview).toBeVisible()
  })
})

test('renaming a note from the pinned Note info rail saves its new address', async ({ page }) => {
  const originalSlug = 'editor-dialog-rename'
  const newSlug = 'editor-dialog-renamed'
  const location = { space: SPACE, category: CATEGORY }
  const posts = `/api/spaces/${SPACE}/${CATEGORY}/posts`
  const editor = `/_kanri/write/${SPACE}/${CATEGORY}`
  const title = 'Note for Rename'
  const text = 'Keep this note text after renaming.'

  await ensureNotesSpace(SPACE, 'Editor Dialog E2E')
  await purgePost(newSlug, location)
  try {
    await seedPost(originalSlug, title, { ...location, body: `= ${title}\n\n${text}\n` })
    await page.addInitScript(() => {
      localStorage.setItem('sakka-sidebar-mode', 'pinned')
      localStorage.setItem('sakka-sidebar-side', 'right')
    })
    await page.goto(`${editor}/${originalSlug}`)
    await expect(page.locator('.cm-content')).toBeVisible({ timeout: 10_000 })
    await openNoteInfo(page)

    // Hold the save while a second click arrives. Only offer a rename we can submit.
    const prompts: string[] = []
    page.on('dialog', dialog => {
      prompts.push(dialog.type())
      return dialog.accept(newSlug)
    })
    let release!: () => void
    const hold = new Promise<void>(resolve => { release = resolve })
    await page.route(`**${posts}/${originalSlug}`, async route => {
      if (route.request().method() === 'PUT') await hold
      await route.continue()
    })
    const sent = page.waitForRequest(request =>
      new URL(request.url()).pathname === `${posts}/${originalSlug}` && request.method() === 'PUT')
    const saved = page.waitForResponse(response =>
      new URL(response.url()).pathname === `${posts}/${originalSlug}` && response.request().method() === 'PUT')
    const rename = page.getByTestId('note-info-rename')
    try {
      await rename.click()
      await sent
      await rename.click()
    } finally {
      release()
    }
    expect((await saved).ok()).toBe(true)
    expect(prompts).toEqual(['prompt'])

    const renamed = await page.request.get(`${posts}/${newSlug}`)
    expect(renamed.status()).toBe(200)
    expect(await renamed.json()).toMatchObject({ slug: newSlug, body: expect.stringContaining(text) })
    await expect(page).toHaveURL(`${editor}/${newSlug}`)
  } finally {
    await purgePost(newSlug, location)
    await purgePost(originalSlug, location)
  }
})
