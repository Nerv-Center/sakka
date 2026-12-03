import { test, expect } from './fixtures'
import { ensureNotesSpace, seedPost, deletePost } from './_helpers'

// Shortcuts that must not act behind a modal dialog (the launchers, the
// editor's Escape) leave their keys to it; the editor's Ctrl+S still saves
// from inside one.

test('the card style dialog closes on Escape and keeps Ctrl+K to itself', async ({ page }) => {
  await page.goto('/_kanri/admin/portal')
  await page.getByRole('button', { name: 'Add section', exact: true }).click()
  await page.getByRole('dialog', { name: 'Add section', exact: true }).getByTestId('portal-add-spaces').click()
  const trigger = page.getByTestId('portal-section-row').last().getByTestId('card-style-trigger')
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

    // The meta rail starts closed; its Note info section holds the licence link.
    await page.getByTestId('left-rail-rail').click()
    await expect(page.getByTestId('meta-section-note-info')).toBeVisible({ timeout: 5_000 })
    const noteInfoBody = page.getByTestId('meta-note-info-body')
    if (!(await noteInfoBody.isVisible())) {
      await page.getByTestId('meta-section-note-info').getByRole('button').first().click()
    }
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
