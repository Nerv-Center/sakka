import { test, expect, type Page } from './fixtures'
import { apiBase, apiFetch, deleteMedia, ensureNotesSpace, seedPost, deletePost } from './_helpers'

// The Typst editor (/_kanri/write/<space>/<cat>/<slug>) edits notes, wiki pages
// and the posts the visual editor cannot read; blog posts open in the visual
// editor. These specs drive the Typst editor on notes in a notes space. Notes
// save themselves, so there is no Save draft / Publish pair and no Publishing
// section in Settings; the head is NoteHead (title and tag chips).
//
// The release binary's write rate-limiter (per-IP token bucket: 60-burst,
// 1 token/sec sustained, on POST/PUT/PATCH/DELETE) caps how many mutating
// requests the e2e server accepts. Read-only tests share one seeded note;
// only tests that mutate-and-verify seed their own, to keep the write count
// down. Run with `--workers=1`.
//
// Stable handles used below:
//   notehead-title / notehead-title-input  — note title (click to edit)
//   notehead-tag-add / notehead-tag-input  — tag chip editor
//   notehead-tag-<tag> / notehead-tag-remove-<tag>
//   tab-editor / tab-settings
//   left-rail-back / left-rail-preview / left-rail-rail / left-rail-prefs
//   settings-nav-identity / settings-nav-danger

const SPACE = 'typst-editor-e2e'
const CATEGORY = 'general'
const NOTE = 'typst-editor-note'
const NOTE_TITLE = 'Typst Editor Note'
const NOTE_BODY = '= Typst Editor Note\n\n== What is in a note\n\nSome text.\n'

function seedNote(slug: string, title: string, body?: string) {
  return seedPost(slug, title, { space: SPACE, category: CATEGORY, body })
}

function deleteNote(slug: string) {
  return deletePost(slug, { space: SPACE, category: CATEGORY })
}

function notePath(slug: string) {
  return `/spaces/${SPACE}/${CATEGORY}/posts/${slug}`
}

function openEditor(page: Page, slug: string) {
  return page.goto(`/_kanri/write/${SPACE}/${CATEGORY}/${slug}`)
}

/** Wait until the editor surface is mounted (CodeMirror present). */
async function expectEditorLoaded(page: Page) {
  await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })
}

const STATUS_BAR = '[data-testid="editor-status-bar"]'

/**
 * Notes save themselves after a typing pause. Push that pause out of reach
 * before the page loads, so a save in the test can only come from Ctrl+S.
 */
function saveOnlyOnCtrlS(page: Page) {
  return page.addInitScript(() => localStorage.setItem('sakka-editor-autosave-interval', '600000'))
}

test.beforeAll(async () => {
  await ensureNotesSpace(SPACE, 'Typst Editor E2E')
  await seedNote(NOTE, NOTE_TITLE, NOTE_BODY)
  await apiFetch(notePath(NOTE), { method: 'PUT', body: JSON.stringify({ tags: ['intro', 'sakka'] }) })
})

test.afterAll(async () => {
  await deleteNote(NOTE)
})

test.describe('Editor', () => {
  test('loads an existing note', async ({ page }) => {
    await openEditor(page, NOTE)
    await expectEditorLoaded(page)
    await expect(page.getByTestId('notehead-title')).toHaveText(NOTE_TITLE)
  })

  test('preview toggle shows preview pane', async ({ page }) => {
    await openEditor(page, NOTE)
    await expectEditorLoaded(page)

    await page.getByTestId('left-rail-preview').click()
    // Split preview shows a "Preview" header and the editor stays mounted.
    await expect(page.getByText('Preview', { exact: true }).first()).toBeVisible({ timeout: 10_000 })
    await expect(page.locator('.cm-editor')).toBeVisible()
  })
})

test.describe('Posts table', () => {
  test('sticky and unlisted indicators show in the posts table', async ({ page }) => {
    await seedPost('indicator-test', 'Indicator Test')
    try {
      await apiFetch('/spaces/example/general/posts/indicator-test', {
        method: 'PUT',
        body: JSON.stringify({ sticky: true, visibility: 'unlisted' }),
      })

      await page.goto('/_kanri/s/example/posts')
      await expect(page.getByRole('button', { name: 'Indicator Test' })).toBeVisible({ timeout: 10_000 })

      const row = page.locator('tr', { hasText: 'Indicator Test' })
      await expect(row.getByText('Pinned')).toBeVisible()
      await expect(row.getByText('Unlisted')).toBeVisible()
    } finally {
      await deletePost('indicator-test')
    }
  })
})

test.describe('Keyboard shortcuts', () => {
  test('Ctrl+Shift+P toggles preview', async ({ page }) => {
    await openEditor(page, NOTE)
    await expectEditorLoaded(page)

    await page.keyboard.press('Control+Shift+p')
    await expect(page.getByText('Preview', { exact: true }).first()).toBeVisible({ timeout: 10_000 })

    await page.keyboard.press('Control+Shift+p')
    await expect(page.getByText('Preview', { exact: true })).toHaveCount(0)
  })

  test('Escape closes the preview pane', async ({ page }) => {
    await openEditor(page, NOTE)
    await expectEditorLoaded(page)

    await page.keyboard.press('Control+Shift+p')
    await expect(page.getByText('Preview', { exact: true }).first()).toBeVisible({ timeout: 10_000 })

    await page.keyboard.press('Escape')
    await expect(page.getByText('Preview', { exact: true })).toHaveCount(0)
  })

  test('Ctrl+S saves while CodeMirror has focus', async ({ page }) => {
    const slug = 'ctrl-s-codemirror-e2e'
    await seedNote(slug, 'Ctrl S CodeMirror E2E')
    try {
      await saveOnlyOnCtrlS(page)
      await openEditor(page, slug)
      await expectEditorLoaded(page)

      const editor = page.locator('.cm-content')
      await editor.click()
      await page.keyboard.press('Control+End')
      await editor.pressSequentially(' edit', { delay: 10 })

      const saveResponse = page.waitForResponse(r =>
        r.url().includes(`/posts/${slug}`) && r.request().method() === 'PUT' && r.status() === 200)
      await page.keyboard.press('Control+s')
      await saveResponse
      const note = await (await apiFetch(notePath(slug))).json()
      expect(note.body).toContain(' edit')
    } finally {
      await deleteNote(slug)
    }
  })
})

test.describe('Gutter diff', () => {
  test('no markers on initial load', async ({ page }) => {
    await openEditor(page, NOTE)
    await expectEditorLoaded(page)

    await expect(page.locator('.cm-diff-gutter')).toBeVisible()
    await expect(page.locator('.cm-diff-added')).toHaveCount(0)
    await expect(page.locator('.cm-diff-modified')).toHaveCount(0)
  })

  test('typing shows added markers in the gutter', async ({ page }) => {
    const slug = 'gutter-added-e2e'
    await seedNote(slug, 'Gutter Added E2E')
    try {
      await openEditor(page, slug)
      await expectEditorLoaded(page)

      const editor = page.locator('.cm-content')
      await editor.click()
      await page.keyboard.press('Control+End')
      await page.keyboard.press('Enter')
      await editor.pressSequentially('new line of text', { delay: 10 })

      await expect(page.locator('.cm-diff-added').first()).toBeVisible({ timeout: 5_000 })
    } finally {
      await deleteNote(slug)
    }
  })

  test('modifying a line shows a modified marker', async ({ page }) => {
    const slug = 'gutter-modified-e2e'
    await seedNote(slug, 'Gutter Modified E2E')
    try {
      await openEditor(page, slug)
      await expectEditorLoaded(page)

      const editor = page.locator('.cm-content')
      await editor.click()
      await page.keyboard.press('Control+Home')
      await page.keyboard.press('Shift+End')
      await page.keyboard.type('replaced line')

      await expect(page.locator('.cm-diff-modified').first()).toBeVisible({ timeout: 5_000 })
    } finally {
      await deleteNote(slug)
    }
  })

  test('markers clear after save', async ({ page }) => {
    const slug = 'gutter-clear-e2e'
    await seedNote(slug, 'Gutter Clear E2E')
    try {
      await saveOnlyOnCtrlS(page)
      await openEditor(page, slug)
      await expectEditorLoaded(page)

      const editor = page.locator('.cm-content')
      await editor.click()
      await page.keyboard.press('Control+End')
      await page.keyboard.press('Enter')
      await editor.pressSequentially('temp line', { delay: 10 })
      await expect(page.locator('.cm-diff-added').first()).toBeVisible({ timeout: 5_000 })

      await page.keyboard.press('Control+s')
      await expect(page.locator('.cm-diff-added')).toHaveCount(0, { timeout: 15_000 })
      await expect(page.locator('.cm-diff-modified')).toHaveCount(0)
    } finally {
      await deleteNote(slug)
    }
  })
})

test.describe('Tag chips', () => {
  // The note head (NoteHead) renders tags as chips with an inline add-chip
  // input. The shared note carries the tags "intro" and "sakka"; tests that
  // change tags use their own note, since notes save themselves.
  test('shows existing tags as chips', async ({ page }) => {
    await openEditor(page, NOTE)
    await expectEditorLoaded(page)
    await expect(page.getByTestId('notehead-tag-intro')).toBeVisible()
    await expect(page.getByTestId('notehead-tag-sakka')).toBeVisible()
  })

  test('duplicate tag is not added', async ({ page }) => {
    await openEditor(page, NOTE)
    await expectEditorLoaded(page)

    await page.getByTestId('notehead-tag-add').click()
    const input = page.getByTestId('notehead-tag-input')
    await input.fill('intro')
    await input.press('Enter')

    await expect(page.getByTestId('notehead-tag-intro')).toHaveCount(1)
  })

  test('adding and removing tags persists', async ({ page }) => {
    const slug = 'tag-persist-e2e'
    await seedNote(slug, 'Tag Persist E2E')
    await apiFetch(notePath(slug), { method: 'PUT', body: JSON.stringify({ tags: ['intro'] }) })
    try {
      await openEditor(page, slug)
      await expectEditorLoaded(page)

      await page.getByTestId('notehead-tag-add').click()
      const input = page.getByTestId('notehead-tag-input')
      await input.fill('persisted')
      await input.press('Enter')
      await expect(page.getByTestId('notehead-tag-persisted')).toBeVisible()
      await page.getByTestId('notehead-tag-remove-intro').click()
      await expect(page.getByTestId('notehead-tag-intro')).toHaveCount(0)

      await expect.poll(async () => (await (await apiFetch(notePath(slug))).json()).tags, { timeout: 15_000 })
        .toEqual(['persisted'])
    } finally {
      await deleteNote(slug)
    }
  })
})

test.describe('Drag-and-drop media', () => {
  test('drop overlay appears on file drag', async ({ page }) => {
    await openEditor(page, NOTE)
    await expectEditorLoaded(page)

    const editorContainer = page.locator('.cm-editor').locator('..')
    const box = await editorContainer.boundingBox()
    await page.evaluate(({ x, y }) => {
      const dt = new DataTransfer()
      dt.items.add(new File([''], 'test.png', { type: 'image/png' }))
      const target = document.elementFromPoint(x, y)!
      let el: Element | null = target
      while (el && !el.getAttribute?.('class')?.includes('relative')) el = el.parentElement
      if (!el) el = target
      el.dispatchEvent(new DragEvent('dragenter', { bubbles: true, dataTransfer: dt }))
    }, { x: box!.x + box!.width / 2, y: box!.y + box!.height / 2 })

    await expect(page.getByText('Drop to upload & insert')).toBeVisible({ timeout: 3_000 })

    await page.evaluate(({ x, y }) => {
      const target = document.elementFromPoint(x, y)!
      let el: Element | null = target
      while (el && !el.getAttribute?.('class')?.includes('relative')) el = el.parentElement
      if (!el) el = target
      el.dispatchEvent(new DragEvent('dragleave', { bubbles: true }))
    }, { x: box!.x + box!.width / 2, y: box!.y + box!.height / 2 })

    await expect(page.getByText('Drop to upload & insert')).not.toBeVisible()
  })

  test('dropping an image uploads and inserts a #media snippet', async ({ page }) => {
    const slug = 'dnd-upload-e2e'
    await seedNote(slug, 'DnD Upload E2E')
    const filename = `e2e-drop-test-${Date.now()}.png`
    try {
      await openEditor(page, slug)
      await expectEditorLoaded(page)

      const pngBase64 = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=='
      const editorContainer = page.locator('.cm-editor').locator('..')
      const box = await editorContainer.boundingBox()

      await page.evaluate(
        async ({ pngBase64, filename, x, y }) => {
          const binary = atob(pngBase64)
          const bytes = new Uint8Array(binary.length)
          for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i)
          const file = new File([bytes], filename, { type: 'image/png' })
          const dt = new DataTransfer()
          dt.items.add(file)
          const target = document.elementFromPoint(x, y)!
          let el: Element | null = target
          while (el && !el.getAttribute?.('class')?.includes('relative')) el = el.parentElement
          if (!el) el = target
          el.dispatchEvent(new DragEvent('dragenter', { bubbles: true, dataTransfer: dt }))
          el.dispatchEvent(new DragEvent('dragover', { bubbles: true, dataTransfer: dt }))
          el.dispatchEvent(new DragEvent('drop', { bubbles: true, dataTransfer: dt }))
        },
        { pngBase64, filename, x: box!.x + box!.width / 2, y: box!.y + box!.height / 2 },
      )

      const cmContent = page.locator('.cm-content')
      await expect(cmContent).toContainText(`#media("/media/${SPACE}/${filename}")`, { timeout: 10_000 })
    } finally {
      await deleteMedia(`${SPACE}/${filename}`)
      await deleteNote(slug)
    }
  })
})

test.describe('Snippet toolbar', () => {
  test('GET /api/snippets returns built-in snippets', async () => {
    // The endpoint is public; no auth header needed.
    const res = await fetch(`${apiBase()}/snippets`)
    expect(res.ok).toBe(true)
    const snippets = await res.json()
    expect(Array.isArray(snippets)).toBe(true)
    expect(snippets.length).toBeGreaterThanOrEqual(3)

    const labels = snippets.map((s: { label: string }) => s.label)
    expect(labels).toContain('Table')
    expect(labels).toContain('Accordion')
    expect(labels).toContain('Spoiler')
  })

  test('toolbar renders format + structure + insert buttons', async ({ page }) => {
    await openEditor(page, NOTE)
    await expectEditorLoaded(page)

    await expect(page.getByTestId('toolbar-btn-bold')).toBeVisible()
    await expect(page.getByTestId('toolbar-btn-italic')).toBeVisible()
    await expect(page.getByTestId('toolbar-btn-h1')).toBeVisible()
    await expect(page.getByTestId('toolbar-btn-media')).toBeVisible()
    await expect(page.getByTestId('toolbar-btn-accordion')).toBeVisible()
  })

  test('clicking a toolbar button inserts its snippet', async ({ page }) => {
    const slug = 'toolbar-insert-e2e'
    await seedNote(slug, 'Toolbar Insert E2E')
    try {
      await openEditor(page, slug)
      await expectEditorLoaded(page)

      const editor = page.locator('.cm-content')
      await editor.click()
      await page.keyboard.press('Control+End')
      await page.getByTestId('toolbar-btn-media').click()

      await expect(editor).toContainText('#media(', { timeout: 5_000 })
    } finally {
      await deleteNote(slug)
    }
  })
})

test.describe('Editor chrome', () => {
  test('top bar shows path crumbs; left rail has back/preview/outline', async ({ page }) => {
    await openEditor(page, NOTE)
    await expectEditorLoaded(page)

    await expect(page.getByTestId('top-bar-crumb-space')).toBeVisible()
    await expect(page.getByTestId('top-bar-crumb-slug')).toHaveText(NOTE)
    await expect(page.getByTestId('left-rail-back')).toBeVisible()
    await expect(page.getByTestId('left-rail-preview')).toBeVisible()
    await expect(page.getByTestId('left-rail-rail')).toBeVisible()
  })

  test('settings tab exposes identity and danger sections', async ({ page }) => {
    await openEditor(page, NOTE)
    await expectEditorLoaded(page)

    await page.getByTestId('tab-settings').click()
    await expect(page.getByTestId('settings-nav-identity')).toBeVisible()
    await expect(page.getByTestId('settings-nav-danger')).toBeVisible()
    await expect(page.getByTestId('settings-nav-publishing')).toHaveCount(0)
  })

  test('status bar shows cursor position and language', async ({ page }) => {
    await openEditor(page, NOTE)
    await expectEditorLoaded(page)

    const statusBar = page.locator(STATUS_BAR)
    await expect(statusBar).toBeVisible({ timeout: 5_000 })
    await expect(statusBar.getByText(/Ln \d+, Col \d+/)).toBeVisible()
    await expect(statusBar.getByText('Typst')).toBeVisible()
  })

  test('outline rail toggles from the left rail', async ({ page }) => {
    await openEditor(page, NOTE)
    await expectEditorLoaded(page)

    // The rail's outline section lists the note's headings.
    await page.getByTestId('left-rail-rail').click()
    await expect(page.getByTestId('meta-section-outline').getByText('What is in a note').first()).toBeVisible({ timeout: 5_000 })

    await page.getByTestId('left-rail-rail').click()
    await expect(page.getByTestId('meta-section-outline')).toHaveCount(0)
  })

  test('preview focus mode hides the editor', async ({ page }) => {
    await openEditor(page, NOTE)
    await expectEditorLoaded(page)

    await page.getByTestId('left-rail-preview').click()
    await expect(page.getByText('Preview', { exact: true }).first()).toBeVisible({ timeout: 10_000 })
    await page.getByRole('button', { name: 'Focus preview', exact: true }).click()

    // Editor hidden in focus:preview; the focus tab bar's Editor tab brings it back.
    await expect(page.locator('.cm-editor')).not.toBeVisible()
    await page.getByRole('button', { name: 'Editor', exact: true }).click()
    await expect(page.locator('.cm-editor')).toBeVisible()
  })

  test('split preview has a drag handle', async ({ page }) => {
    await openEditor(page, NOTE)
    await expectEditorLoaded(page)

    await page.getByTestId('left-rail-preview').click()
    await expect(page.getByText('Preview', { exact: true }).first()).toBeVisible({ timeout: 10_000 })

    const handle = page.locator('.cursor-col-resize')
    await expect(handle).toBeVisible()
    await expect(handle.locator('.i-carbon-draggable')).toBeVisible()
  })

  test('split lock hides the drag handle', async ({ page }) => {
    await openEditor(page, NOTE)
    await expectEditorLoaded(page)

    await page.getByTestId('left-rail-preview').click()
    await expect(page.getByText('Preview', { exact: true }).first()).toBeVisible({ timeout: 10_000 })
    await expect(page.locator('.i-carbon-draggable')).toBeVisible()

    await page.getByRole('button', { name: 'Lock split ratio', exact: true }).click()
    await expect(page.locator('.i-carbon-draggable')).not.toBeVisible()
    await expect(page.getByRole('button', { name: 'Unlock split ratio', exact: true })).toBeVisible()

    await page.getByRole('button', { name: 'Unlock split ratio', exact: true }).click()
    await expect(page.locator('.i-carbon-draggable')).toBeVisible()
  })
})

test.describe('Quick settings popover', () => {
  test('opens from the left rail prefs button showing the six controls', async ({ page }) => {
    await openEditor(page, NOTE)
    await expectEditorLoaded(page)

    await page.getByTestId('left-rail-prefs').click()
    const popover = page.getByTestId('quick-settings-popover')
    await expect(popover).toBeVisible({ timeout: 5_000 })

    await expect(popover.getByText('Preview layout')).toBeVisible()
    await expect(popover.getByText('Split ratio')).toBeVisible()
    // The font-size control's row label is "Font size" ("Editor font size" is
    // only the settings-search catalog label, not the rendered row).
    await expect(popover.getByText('Font size')).toBeVisible()
    await expect(popover.getByText('Word wrap')).toBeVisible()
    await expect(popover.getByText('Vim mode')).toBeVisible()
    await expect(popover.getByText('Autosave')).toBeVisible()
  })

  test('word-wrap toggle in the popover persists to the API', async ({ page }) => {
    await openEditor(page, NOTE)
    await expectEditorLoaded(page)

    await page.getByTestId('left-rail-prefs').click()
    const popover = page.getByTestId('quick-settings-popover')
    await expect(popover).toBeVisible({ timeout: 5_000 })

    const wordWrapRow = popover.locator('.flex.items-center.justify-between', { hasText: 'Word wrap' })
    await wordWrapRow.getByRole('switch').click()
    await page.waitForTimeout(1000)  // intentional: debounced preference save

    const res = await apiFetch('/settings/user')
    const data = await res.json() as { values: Record<string, string> }
    expect(data.values['word-wrap']).toBe('1')

    // Reset the preference.
    await apiFetch('/settings/user', {
      method: 'PATCH',
      body: JSON.stringify({ 'word-wrap': '0' }),
    }).catch(() => {})
  })

  test('"All editor settings" link navigates to /settings/editor with the Editor section visible', async ({ page }) => {
    await openEditor(page, NOTE)
    await expectEditorLoaded(page)

    await page.getByTestId('left-rail-prefs').click()
    const popover = page.getByTestId('quick-settings-popover')
    await expect(popover).toBeVisible({ timeout: 5_000 })

    await popover.getByRole('link', { name: 'All editor settings' }).click()
    await expect(page).toHaveURL(/\/settings\/editor$/)

    // Lands on the shared settings shell (defaults to the Layout section);
    // switch to Editor and confirm its real content renders, not just the
    // rail item.
    await page.getByTestId('shell-rail-item-editor').click()
    await expect(page.getByText('Word wrap')).toBeVisible()
  })

  test('closes on Escape, a second press on the prefs button and a press outside', async ({ page }) => {
    await openEditor(page, NOTE)
    await expectEditorLoaded(page)

    const gear = page.getByTestId('left-rail-prefs')
    const popover = page.getByTestId('quick-settings-popover')
    await gear.click()
    await expect(popover).toBeVisible({ timeout: 5_000 })
    // Opening focuses the first control; Escape closes and gives focus back.
    await expect(popover.getByRole('radio').first()).toBeFocused()
    await page.keyboard.press('Escape')
    await expect(popover).toHaveCount(0)
    await expect(gear).toBeFocused()

    await gear.click()
    await expect(popover).toBeVisible()
    await gear.click()
    await expect(popover).toHaveCount(0)
    await page.waitForTimeout(300)
    await expect(popover).toHaveCount(0)

    await gear.click()
    await expect(popover).toBeVisible()
    await page.getByTestId('notehead-meta').click()
    await expect(popover).toHaveCount(0)
  })

  test('opens again on a press right after Escape, and the gear closes it with focus inside', async ({ page }) => {
    await openEditor(page, NOTE)
    await expectEditorLoaded(page)

    const gear = page.getByTestId('left-rail-prefs')
    const popover = page.getByTestId('quick-settings-popover')
    await gear.click()
    await expect(popover).toBeVisible({ timeout: 5_000 })
    await page.keyboard.press('Escape')
    await gear.click()
    await expect(popover).toBeVisible()
    await expect(gear).toHaveAttribute('aria-expanded', 'true')

    await popover.getByRole('switch').first().focus()
    await gear.click()
    await expect(popover).toHaveCount(0)
    await page.waitForTimeout(300)
    await expect(popover).toHaveCount(0)
    // The close puts back the gear's own attributes: it has no aria-expanded of its own.
    await expect(gear).not.toHaveAttribute('aria-expanded')
  })
})

test.describe('Editor metadata display', () => {
  test('note head shows the word count and edit time', async ({ page }) => {
    await openEditor(page, NOTE)
    await expectEditorLoaded(page)

    await expect(page.getByTestId('notehead-meta')).toBeVisible()
    await expect(page.getByTestId('notehead-meta')).toContainText('words')
  })

  test('status bar shows a relative save time after saving', async ({ page }) => {
    const slug = 'meta-savetime-e2e'
    await seedNote(slug, 'Meta SaveTime E2E')
    try {
      await saveOnlyOnCtrlS(page)
      await openEditor(page, slug)
      await expectEditorLoaded(page)

      const editor = page.locator('.cm-content')
      await editor.click()
      await page.keyboard.press('Control+End')
      await editor.pressSequentially(' edit', { delay: 10 })
      await page.keyboard.press('Control+s')
      await expect(page.locator(STATUS_BAR).getByText(/Saved just now/)).toBeVisible({ timeout: 10_000 })
    } finally {
      await deleteNote(slug)
    }
  })
})
