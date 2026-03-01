import { test, expect, type Page, type Locator } from '@playwright/test'
import { pickSearchSelect } from './helpers'

const API = `http://localhost:${process.env.TEST_PORT || 4445}/api`

test.describe('Editor', () => {
  test('loads existing post', async ({ page }) => {
    // Reset hello-world title in case a previous run left it modified
    await fetch(`${API}/spaces/example/general/posts/hello-world`, {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ title: 'Hello World' }),
    })

    await page.goto('/_admin/editor/example/general/hello-world')
    // Title should be populated
    const titleInput = page.locator('input[placeholder="Post title"]')
    await expect(titleInput).toHaveValue('Hello World', { timeout: 10_000 })
    // CodeMirror editor should be present
    await expect(page.locator('.cm-editor')).toBeVisible()
  })

  test('create, edit, and delete a post', async ({ page }) => {
    // 1. Navigate to new post
    await page.goto('/_admin/editor')
    // Back link in toolbar
    await expect(page.locator('main button:has-text("Posts")')).toBeVisible({ timeout: 10_000 })

    // 2. Fill in the form
    const titleInput = page.locator('input[placeholder="Post title"]')
    await titleInput.fill('E2E Test Post')

    // Select space and category via SearchSelect dropdowns
    await pickSearchSelect(page, 'Space...', 'Example')
    // Wait briefly for categories to load after space selection
    await page.waitForTimeout(500)
    await pickSearchSelect(page, 'Category...', 'General')

    // Type in CodeMirror
    const editor = page.locator('.cm-content')
    await editor.click()
    await editor.pressSequentially('= E2E Test\n\nThis is a test post.', { delay: 10 })

    // 3. Save
    await page.getByRole('button', { name: 'Save' }).click()

    // Should redirect to edit URL
    await expect(page).toHaveURL(/\/_admin\/editor\/example\/general\/e2e-test-post/, { timeout: 10_000 })
    await expect(page.getByText('Saved')).toBeVisible()

    // 4. Edit the title
    await titleInput.clear()
    await titleInput.fill('E2E Test Post Updated')
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByText('Saved')).toBeVisible()

    // 5. Delete — set up dialog handler before clicking
    page.once('dialog', dialog => dialog.accept())
    await page.getByRole('button', { name: 'Delete' }).click()

    // Should navigate back to posts
    await expect(page).toHaveURL(/\/_admin\/posts/, { timeout: 5000 })
  })

  test('preview toggle shows preview pane', async ({ page }) => {
    await page.goto('/_admin/editor/example/general/hello-world')
    // Wait for editor to load
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Toggle preview on
    await page.getByRole('button', { name: 'Preview' }).click()

    // Preview pane should appear (the editor splits into two halves via v-html div)
    await expect(page.locator('.w-1\\/2')).toBeVisible({ timeout: 10_000 })
  })

  test('shows context-aware save buttons and status in panel', async ({ page }) => {
    await page.goto('/_admin/editor/example/general/hello-world')
    // Wait for editor to load
    const titleInput = page.locator('input[placeholder="Post title"]')
    await expect(titleInput).toBeVisible({ timeout: 10_000 })

    // The scaffold post is published (draft=false), so toolbar should show "Update"
    const updateBtn = page.getByRole('button', { name: 'Update' })
    await expect(updateBtn).toBeVisible()

    // Open the Publish panel — status badge should show "Published"
    const publishTab = page.getByRole('button', { name: 'Publish' }).first()
    await publishTab.click()
    await expect(page.getByText('Published')).toBeVisible({ timeout: 5_000 })
  })
})

test.describe('Publishing settings', () => {
  test('draft post shows Save Draft and Publish buttons', async ({ page }) => {
    // Create a draft post via API
    await fetch(`${API}/spaces/example/general/posts`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ title: 'Pub Test Draft', body: 'content', draft: true }),
    })

    await page.goto('/_admin/editor/example/general/pub-test-draft')
    const titleInput = page.locator('input[placeholder="Post title"]')
    await expect(titleInput).toBeVisible({ timeout: 10_000 })

    // Draft post toolbar should have "Save Draft" and action "Publish" button
    await expect(page.getByRole('button', { name: 'Save Draft' })).toBeVisible()
    // Use exact match to distinguish from the panel tab "Publish"
    await expect(page.locator('button').filter({ hasText: /^Publish$/ })).toBeVisible()

    // Clean up
    await fetch(`${API}/spaces/example/general/posts/pub-test-draft`, { method: 'DELETE' })
  })

  test('published post shows Update button', async ({ page }) => {
    await page.goto('/_admin/editor/example/general/hello-world')
    const titleInput = page.locator('input[placeholder="Post title"]')
    await expect(titleInput).toBeVisible({ timeout: 10_000 })

    // Published post should show "Update" only
    await expect(page.getByRole('button', { name: 'Update' })).toBeVisible()
    // Should NOT have Save Draft or Publish
    await expect(page.getByRole('button', { name: 'Save Draft' })).not.toBeVisible()
  })

  test('publishing panel shows schedule and visibility controls', async ({ page }) => {
    await page.goto('/_admin/editor/example/general/hello-world')
    const titleInput = page.locator('input[placeholder="Post title"]')
    await expect(titleInput).toBeVisible({ timeout: 10_000 })

    // Open the Publish panel tab
    const publishTab = page.getByRole('button', { name: 'Publish' }).first()
    await publishTab.click()

    // Should see publish date, schedule, visibility, and sticky controls
    await expect(page.locator('input[type="date"]')).toBeVisible({ timeout: 5_000 })
    await expect(page.locator('input[type="datetime-local"]')).toBeVisible()
    await expect(page.locator('select')).toBeVisible()
    await expect(page.getByText('Sticky (pin to top)')).toBeVisible()
  })

  test('setting schedule shows Schedule button on draft', async ({ page }) => {
    // Create a draft post
    await fetch(`${API}/spaces/example/general/posts`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ title: 'Schedule Test', body: 'content', draft: true }),
    })

    await page.goto('/_admin/editor/example/general/schedule-test')
    const titleInput = page.locator('input[placeholder="Post title"]')
    await expect(titleInput).toBeVisible({ timeout: 10_000 })

    // Open Publish panel tab (the first "Publish" button is the panel tab with an icon)
    const publishTab = page.getByRole('button', { name: 'Publish' }).first()
    await publishTab.click()

    const schedulePicker = page.locator('input[type="datetime-local"]')
    await schedulePicker.fill('2099-12-31T23:59')

    // Toolbar should now show "Schedule" instead of "Publish"
    await expect(page.getByRole('button', { name: 'Schedule', exact: true })).toBeVisible()

    // Clean up
    await fetch(`${API}/spaces/example/general/posts/schedule-test`, { method: 'DELETE' })
  })

  test('editable date persists after save', async ({ page }) => {
    await page.goto('/_admin/editor/example/general/hello-world')
    const titleInput = page.locator('input[placeholder="Post title"]')
    await expect(titleInput).toBeVisible({ timeout: 10_000 })

    // Open Publish panel and change the date
    const publishTab = page.getByRole('button', { name: 'Publish' }).first()
    await publishTab.click()

    const dateInput = page.locator('input[type="date"]')
    await dateInput.fill('2025-06-15')

    // Save (Update button for published post)
    await page.getByRole('button', { name: 'Update' }).click()
    await expect(page.getByText('Saved')).toBeVisible({ timeout: 10_000 })

    // Reload and verify date persisted
    await page.reload()
    await expect(titleInput).toBeVisible({ timeout: 10_000 })
    await publishTab.click()
    await expect(dateInput).toHaveValue('2025-06-15')

    // Restore original date
    await fetch(`${API}/spaces/example/general/posts/hello-world`, {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ date: '2026-01-01' }),
    })
  })

  test('sticky and unlisted indicators in post table', async ({ page }) => {
    // Create a sticky unlisted post via API
    await fetch(`${API}/spaces/example/general/posts`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        title: 'Indicator Test', body: 'content', draft: false,
        sticky: true, visibility: 'unlisted',
      }),
    })

    await page.goto('/_admin/posts')
    await expect(page.getByText('Indicator Test')).toBeVisible({ timeout: 10_000 })

    // Should show Pinned and Unlisted badges
    const row = page.locator('tr', { hasText: 'Indicator Test' })
    await expect(row.getByText('Pinned')).toBeVisible()
    await expect(row.getByText('Unlisted')).toBeVisible()

    // Clean up
    await fetch(`${API}/spaces/example/general/posts/indicator-test`, { method: 'DELETE' })
  })
})

test.describe('Keyboard shortcuts', () => {
  test('Ctrl+S saves the post', async ({ page }) => {
    // Reset title in case a previous run left it modified
    await fetch(`${API}/spaces/example/general/posts/hello-world`, {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ title: 'Hello World' }),
    })

    await page.goto('/_admin/editor/example/general/hello-world')
    const titleInput = page.locator('input[placeholder="Post title"]')
    await expect(titleInput).toHaveValue('Hello World', { timeout: 10_000 })

    // Modify title to trigger unsaved state
    await titleInput.fill('Hello World Shortcut Test')
    await expect(page.getByText('Unsaved changes')).toBeVisible()

    // Save via Ctrl+S
    await page.keyboard.press('Control+s')
    await expect(page.getByText('Saved')).toBeVisible({ timeout: 5000 })

    // Restore original title
    await titleInput.fill('Hello World')
    await page.keyboard.press('Control+s')
    await expect(page.getByText('Saved')).toBeVisible({ timeout: 5000 })
  })

  test('Ctrl+Shift+P toggles preview', async ({ page }) => {
    await page.goto('/_admin/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Open preview
    await page.keyboard.press('Control+Shift+p')
    await expect(page.locator('.w-1\\/2')).toBeVisible({ timeout: 10_000 })

    // Close preview
    await page.keyboard.press('Control+Shift+p')
    await expect(page.locator('.w-1\\/2')).not.toBeVisible()
  })

  test('Ctrl+Shift+H toggles history panel', async ({ page }) => {
    await page.goto('/_admin/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Open history
    await page.keyboard.press('Control+Shift+h')
    await expect(page.getByText('Version History')).toBeVisible({ timeout: 5000 })

    // Close history
    await page.keyboard.press('Control+Shift+h')
    await expect(page.getByText('Version History')).not.toBeVisible()
  })

  test('Escape closes preview pane', async ({ page }) => {
    await page.goto('/_admin/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Open preview
    await page.keyboard.press('Control+Shift+p')
    await expect(page.locator('.w-1\\/2')).toBeVisible({ timeout: 10_000 })

    // Close with Escape
    await page.keyboard.press('Escape')
    await expect(page.locator('.w-1\\/2')).not.toBeVisible()
  })

  test('Ctrl+S works inside CodeMirror', async ({ page }) => {
    await page.goto('/_admin/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Click into CodeMirror and type
    const editor = page.locator('.cm-content')
    await editor.click()
    await editor.pressSequentially(' ', { delay: 10 })
    await expect(page.getByText('Unsaved changes')).toBeVisible()

    // Save via Ctrl+S while CodeMirror has focus
    await page.keyboard.press('Control+s')
    await expect(page.getByText('Saved')).toBeVisible({ timeout: 5000 })
  })
})

test.describe('Gutter diff', () => {
  test('no markers on initial load', async ({ page }) => {
    await page.goto('/_admin/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // The diff gutter should exist but have no change markers
    await expect(page.locator('.cm-diff-gutter')).toBeVisible()
    await expect(page.locator('.cm-diff-added')).toHaveCount(0)
    await expect(page.locator('.cm-diff-modified')).toHaveCount(0)
  })

  test('typing shows added markers in gutter', async ({ page }) => {
    await page.goto('/_admin/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Click at end of document and add new lines
    const editor = page.locator('.cm-content')
    await editor.click()
    await page.keyboard.press('End')
    await page.keyboard.press('Enter')
    await editor.pressSequentially('new line of text', { delay: 10 })

    // Should show at least one added marker
    await expect(page.locator('.cm-diff-added').first()).toBeVisible({ timeout: 5000 })
  })

  test('modifying a line shows modified marker', async ({ page }) => {
    await page.goto('/_admin/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Select the first line and replace it
    const editor = page.locator('.cm-content')
    await editor.click()
    await page.keyboard.press('Home')
    await page.keyboard.press('Shift+End')
    await page.keyboard.type('replaced line')

    // Should show a modified marker
    await expect(page.locator('.cm-diff-modified').first()).toBeVisible({ timeout: 5000 })
  })

  test('markers clear after save', async ({ page }) => {
    await page.goto('/_admin/editor/example/general/hello-world')
    const titleInput = page.locator('input[placeholder="Post title"]')
    await expect(titleInput).not.toHaveValue('', { timeout: 10_000 })

    // Type in editor to create markers
    const editor = page.locator('.cm-content')
    await editor.click()
    await page.keyboard.press('End')
    await page.keyboard.press('Enter')
    await editor.pressSequentially('temp line', { delay: 10 })

    // Markers should appear
    await expect(page.locator('.cm-diff-added').first()).toBeVisible({ timeout: 5000 })

    // Save
    await page.keyboard.press('Control+s')
    await expect(page.getByText('Saved')).toBeVisible({ timeout: 5000 })

    // Markers should clear (baseline updated to saved content)
    await expect(page.locator('.cm-diff-added')).toHaveCount(0, { timeout: 5000 })
    await expect(page.locator('.cm-diff-modified')).toHaveCount(0)
  })
})

test.describe('MergeView diff', () => {
  // Helper: ensure post is loaded and save to create a git commit
  async function setupWithVersion(page: import('@playwright/test').Page) {
    await page.goto('/_admin/editor/example/general/hello-world')
    const titleInput = page.locator('input[placeholder="Post title"]')
    await expect(titleInput).not.toHaveValue('', { timeout: 10_000 })

    // Save to ensure at least one git version exists
    await page.keyboard.press('Control+s')
    await expect(page.getByText('Saved')).toBeVisible({ timeout: 5000 })
  }

  // Helper: open history panel and click the first version entry
  async function openDiffMode(page: import('@playwright/test').Page) {
    await page.keyboard.press('Control+Shift+h')
    await expect(page.getByText('Version History')).toBeVisible({ timeout: 5000 })

    // Version entries are buttons inside the history panel (w-80 sidebar)
    const historyPanel = page.locator('.w-80').filter({ hasText: 'Version History' })
    const versionEntry = historyPanel.locator('button').first()
    await expect(versionEntry).toBeVisible({ timeout: 5000 })
    await versionEntry.click()

    await expect(page.locator('.cm-mergeView')).toBeVisible({ timeout: 10_000 })
    return versionEntry
  }

  test('clicking a version opens MergeView', async ({ page }) => {
    await setupWithVersion(page)
    await openDiffMode(page)

    // Side labels should be visible
    await expect(page.getByText('Old version')).toBeVisible()
    await expect(page.getByText('Current content')).toBeVisible()

    // "Load this version" button should exist
    await expect(page.getByRole('button', { name: 'Load this version' })).toBeVisible()

    // Normal editor should be hidden (gutter only exists in the main editor)
    await expect(page.locator('.cm-diff-gutter')).not.toBeVisible()
  })

  test('Escape closes diff mode', async ({ page }) => {
    await setupWithVersion(page)
    await openDiffMode(page)

    // Close with Escape
    await page.keyboard.press('Escape')
    await expect(page.locator('.cm-mergeView')).not.toBeVisible()

    // Normal editor should be back
    await expect(page.locator('.cm-diff-gutter')).toBeVisible()

    // History panel should still be open
    await expect(page.getByText('Version History')).toBeVisible()
  })

  test('load this version restores content and marks unsaved', async ({ page }) => {
    await page.goto('/_admin/editor/example/general/hello-world')
    const titleInput = page.locator('input[placeholder="Post title"]')
    await expect(titleInput).not.toHaveValue('', { timeout: 10_000 })

    // Save twice with different titles to create multiple versions
    const originalTitle = await titleInput.inputValue()
    await titleInput.clear()
    await titleInput.fill('MergeView Restore Test V1')
    await page.keyboard.press('Control+s')
    await expect(page.getByText('Saved')).toBeVisible({ timeout: 5000 })

    await titleInput.clear()
    await titleInput.fill('MergeView Restore Test V2')
    await page.keyboard.press('Control+s')
    await expect(page.getByText('Saved')).toBeVisible({ timeout: 5000 })

    // Open history — should have multiple versions
    await page.keyboard.press('Control+Shift+h')
    await expect(page.getByText('Version History')).toBeVisible({ timeout: 5000 })

    // Click an older version (not the latest)
    const historyPanel = page.locator('.w-80').filter({ hasText: 'Version History' })
    const versionEntries = historyPanel.locator('button')
    await expect(versionEntries.first()).toBeVisible({ timeout: 5000 })
    const count = await versionEntries.count()
    await versionEntries.nth(Math.min(1, count - 1)).click()
    await expect(page.locator('.cm-mergeView')).toBeVisible({ timeout: 10_000 })

    // Accept the confirm dialog, then click "Load this version"
    page.once('dialog', dialog => dialog.accept())
    await page.getByRole('button', { name: 'Load this version' }).click()

    // Diff mode should close
    await expect(page.locator('.cm-mergeView')).not.toBeVisible({ timeout: 5000 })

    // Should show unsaved changes
    await expect(page.getByText('Unsaved changes')).toBeVisible()

    // Restore original title
    await titleInput.clear()
    await titleInput.fill(originalTitle)
    await page.keyboard.press('Control+s')
    await expect(page.getByText('Saved')).toBeVisible({ timeout: 5000 })
  })

  test('clicking same version again closes diff', async ({ page }) => {
    await setupWithVersion(page)
    const versionEntry = await openDiffMode(page)

    // Click the same version again to toggle off
    await versionEntry.click()
    await expect(page.locator('.cm-mergeView')).not.toBeVisible({ timeout: 5000 })
  })
})

test.describe('Tag autocomplete', () => {
  test('shows existing tags as chips', async ({ page }) => {
    await page.goto('/_admin/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // The hello-world post has tags ["intro", "sakka"]
    const tagChips = page.locator('span:has-text("×")').filter({ hasText: /^(intro|sakka)/ })
    await expect(tagChips).toHaveCount(2)
  })

  test('typing shows autocomplete suggestions', async ({ page }) => {
    await page.goto('/_admin/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Remove existing tags first so they appear as suggestions
    const removeButtons = page.locator('span:has-text("intro") button')
    await removeButtons.click()

    // Type in the tag input
    const tagInput = page.locator('input[placeholder="Add tag..."]')
    await tagInput.fill('int')

    // Should show dropdown with "intro" suggestion
    const dropdown = page.locator('div:has-text("intro")').filter({ hasText: /^\d+$/ }).locator('..')
    await expect(page.locator('text=intro').last()).toBeVisible({ timeout: 3000 })
  })

  test('Enter adds a new custom tag', async ({ page }) => {
    await page.goto('/_admin/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    const tagInput = page.locator('input[placeholder="Add tag..."]')
    await tagInput.fill('newtag')
    await tagInput.press('Enter')

    // New tag should appear as a chip
    await expect(page.locator('span:has-text("newtag")')).toBeVisible()
    // Input should be cleared
    await expect(tagInput).toHaveValue('')
  })

  test('Backspace removes last tag', async ({ page }) => {
    await page.goto('/_admin/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Should have 2 tag chips initially (indigo pill style)
    const tagChips = page.locator('.bg-indigo-50')
    await expect(tagChips).toHaveCount(2, { timeout: 3000 })

    // Focus input and press Backspace
    const tagInput = page.locator('input[placeholder="Add tag..."]')
    await tagInput.focus()
    await tagInput.press('Backspace')

    // Should have 1 tag chip remaining
    await expect(tagChips).toHaveCount(1)
  })

  test('clicking suggestion adds tag', async ({ page }) => {
    await page.goto('/_admin/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Remove "intro" so it appears as a suggestion
    await page.locator('span:has-text("intro") button').click()
    await expect(page.locator('.bg-indigo-50')).toHaveCount(1, { timeout: 3000 })

    // Type to trigger autocomplete and click the suggestion
    const tagInput = page.locator('input[placeholder="Add tag..."]')
    await tagInput.fill('int')
    const suggestion = page.locator('.shadow-lg div').filter({ hasText: 'intro' }).first()
    await expect(suggestion).toBeVisible({ timeout: 3000 })
    await suggestion.click()

    // Tag should be added back as a chip
    await expect(page.locator('.bg-indigo-50')).toHaveCount(2)
    // Input should be cleared and still focused for next entry
    await expect(tagInput).toHaveValue('')
  })

  test('× button removes a tag', async ({ page }) => {
    await page.goto('/_admin/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    const tagChips = page.locator('.bg-indigo-50')
    await expect(tagChips).toHaveCount(2, { timeout: 3000 })

    // Click the × button on the first tag
    await tagChips.first().locator('button').click()
    await expect(tagChips).toHaveCount(1)
  })

  test('duplicate tag is not added', async ({ page }) => {
    await page.goto('/_admin/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })
    await expect(page.locator('.bg-indigo-50')).toHaveCount(2, { timeout: 3000 })

    // Try adding "intro" which already exists
    const tagInput = page.locator('input[placeholder="Add tag..."]')
    await tagInput.fill('intro')
    await tagInput.press('Enter')

    // Should still have exactly 2 chips
    await expect(page.locator('.bg-indigo-50')).toHaveCount(2)
  })

  test('blur auto-commits typed text', async ({ page }) => {
    await page.goto('/_admin/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })
    await expect(page.locator('.bg-indigo-50')).toHaveCount(2, { timeout: 3000 })

    // Type a tag and click away to trigger blur
    const tagInput = page.locator('input[placeholder="Add tag..."]')
    await tagInput.fill('blurtag')
    await page.locator('input[placeholder="Post title"]').click()

    // Wait for the 150ms blur delay
    await page.waitForTimeout(300)

    // Tag should have been committed
    await expect(page.locator('span:has-text("blurtag")')).toBeVisible()
    await expect(page.locator('.bg-indigo-50')).toHaveCount(3)
  })

  test('selected tags are excluded from suggestions', async ({ page }) => {
    await page.goto('/_admin/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // "intro" is already selected — search for it
    const tagInput = page.locator('input[placeholder="Add tag..."]')
    await tagInput.fill('intro')

    // The dropdown should either not appear or not contain "intro"
    // Wait briefly to ensure any dropdown would have appeared
    await page.waitForTimeout(300)
    const dropdown = page.locator('.shadow-lg .max-h-48, .shadow-lg.py-1')
    const introInDropdown = dropdown.locator('div').filter({ hasText: /^intro/ })
    await expect(introInDropdown).toHaveCount(0)
  })

  test('comma adds a tag', async ({ page }) => {
    await page.goto('/_admin/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })
    await expect(page.locator('.bg-indigo-50')).toHaveCount(2, { timeout: 3000 })

    const tagInput = page.locator('input[placeholder="Add tag..."]')
    await tagInput.fill('commatag')
    await tagInput.press(',')

    // Tag should appear as a chip
    await expect(page.locator('span:has-text("commatag")')).toBeVisible()
    await expect(tagInput).toHaveValue('')
  })

  test('autocomplete shows tag count', async ({ page }) => {
    await page.goto('/_admin/editor/example/general/hello-world')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Remove "intro" so it appears as a suggestion with its count
    await page.locator('span:has-text("intro") button').click()

    const tagInput = page.locator('input[placeholder="Add tag..."]')
    await tagInput.fill('int')

    // The suggestion row should show a count number
    const suggestionRow = page.locator('.shadow-lg div').filter({ hasText: 'intro' }).first()
    await expect(suggestionRow).toBeVisible({ timeout: 3000 })
    // Count is rendered as a secondary span with text-gray-400
    const countSpan = suggestionRow.locator('.text-gray-400')
    await expect(countSpan).toBeVisible()
    // Count should be a number (the tag is used on at least 1 post)
    const countText = await countSpan.textContent()
    expect(Number(countText?.trim())).toBeGreaterThan(0)
  })
})

test.describe('Autosave draft', () => {
  test('editing a post and navigating away restores draft on return', async ({ page }) => {
    await page.goto('/_admin/editor/example/general/hello-world')
    const titleInput = page.locator('input[placeholder="Post title"]')
    await expect(titleInput).not.toHaveValue('', { timeout: 10_000 })

    // Capture current server title for cleanup
    const originalTitle = await titleInput.inputValue()

    // Modify title to trigger autosave
    await titleInput.clear()
    await titleInput.fill('Hello Draft Test')
    await expect(page.getByText('Unsaved changes')).toBeVisible()

    // Wait for debounced draft save (2s) plus margin
    await page.waitForTimeout(2500)

    // Navigate away
    await page.goto('/_admin/posts')

    // Navigate back — draft should be silently restored
    await page.goto('/_admin/editor/example/general/hello-world')
    await expect(titleInput).toHaveValue('Hello Draft Test', { timeout: 10_000 })
    await expect(page.getByText('Unsaved changes')).toBeVisible()

    // Restore original title and save to clean up
    await titleInput.clear()
    await titleInput.fill(originalTitle)
    await page.keyboard.press('Control+s')
    await expect(page.getByText('Saved')).toBeVisible({ timeout: 5000 })
  })

  test('draft is cleared after save', async ({ page }) => {
    await page.goto('/_admin/editor/example/general/hello-world')
    const titleInput = page.locator('input[placeholder="Post title"]')
    await expect(titleInput).not.toHaveValue('', { timeout: 10_000 })

    // Capture current server title for cleanup
    const originalTitle = await titleInput.inputValue()

    // Modify and wait for autosave
    await titleInput.clear()
    await titleInput.fill('Draft Clear Test')
    await page.waitForTimeout(2500)

    // Save — should clear the draft
    await page.keyboard.press('Control+s')
    await expect(page.getByText('Saved')).toBeVisible({ timeout: 5000 })

    // Brief pause to let draft clearing propagate in localStorage
    await page.waitForTimeout(500)

    // Navigate away and back — should load server content, not a draft
    await page.goto('/_admin/posts')
    await page.goto('/_admin/editor/example/general/hello-world')
    await expect(titleInput).toHaveValue('Draft Clear Test', { timeout: 10_000 })
    // Should NOT show unsaved (no draft restored)
    await expect(page.getByText('Unsaved changes')).not.toBeVisible()

    // Restore original title
    await titleInput.clear()
    await titleInput.fill(originalTitle)
    await page.keyboard.press('Control+s')
    await expect(page.getByText('Saved')).toBeVisible({ timeout: 5000 })
  })

  test('new post draft is restored', async ({ page }) => {
    await page.goto('/_admin/editor')
    const titleInput = page.locator('input[placeholder="Post title"]')
    await expect(titleInput).toBeVisible({ timeout: 10_000 })

    // Fill in some content
    await titleInput.fill('Unsaved New Post')

    // Select space and category via SearchSelect dropdowns
    await pickSearchSelect(page, 'Space...', 'Example')
    await page.waitForTimeout(500)
    await pickSearchSelect(page, 'Category...', 'General')

    // Wait for autosave
    await page.waitForTimeout(2500)

    // Navigate away
    await page.goto('/_admin/posts')

    // Come back to new post — draft should be restored
    await page.goto('/_admin/editor')
    await expect(titleInput).toHaveValue('Unsaved New Post', { timeout: 10_000 })
    await expect(page.getByText('Unsaved changes')).toBeVisible()
  })
})

test.describe('SearchSelect', () => {
  test('opens dropdown on click and shows options', async ({ page }) => {
    await page.goto('/_admin/editor')
    await expect(page.locator('input[placeholder="Post title"]')).toBeVisible({ timeout: 10_000 })

    // Click the space SearchSelect trigger
    const spaceTrigger = page.locator('button', { hasText: 'Space...' }).first()
    await spaceTrigger.click()

    // Dropdown should appear with search input and at least one option
    const searchInput = page.locator('input[placeholder="Search..."]')
    await expect(searchInput).toBeVisible({ timeout: 3000 })
    await expect(page.locator('.max-h-48 > div').first()).toBeVisible()
  })

  test('filters options by typing', async ({ page }) => {
    await page.goto('/_admin/editor')
    await expect(page.locator('input[placeholder="Post title"]')).toBeVisible({ timeout: 10_000 })

    // Open space dropdown
    const spaceTrigger = page.locator('button', { hasText: 'Space...' }).first()
    await spaceTrigger.click()

    const searchInput = page.locator('input[placeholder="Search..."]')
    await searchInput.fill('zzz_nonexistent')

    // Should show "No results"
    await expect(page.getByText('No results')).toBeVisible()
  })

  test('selects option and updates trigger label', async ({ page }) => {
    await page.goto('/_admin/editor')
    await expect(page.locator('input[placeholder="Post title"]')).toBeVisible({ timeout: 10_000 })

    // Select a space
    await pickSearchSelect(page, 'Space...', 'Example')

    // Trigger should now show "Example" instead of "Space..."
    await expect(page.locator('button', { hasText: 'Example' }).first()).toBeVisible()
  })

  test('keyboard navigation works', async ({ page }) => {
    await page.goto('/_admin/editor')
    await expect(page.locator('input[placeholder="Post title"]')).toBeVisible({ timeout: 10_000 })

    // Open space dropdown
    const spaceTrigger = page.locator('button', { hasText: 'Space...' }).first()
    await spaceTrigger.click()

    const searchInput = page.locator('input[placeholder="Search..."]')
    await expect(searchInput).toBeVisible({ timeout: 3000 })

    // Arrow down to highlight first option
    await searchInput.press('ArrowDown')

    // The first option should be highlighted (bg-indigo-50)
    const firstOption = page.locator('.max-h-48 > div').first()
    await expect(firstOption).toHaveClass(/bg-indigo-50/)

    // Capture the text of the highlighted option before pressing Enter
    const optionText = await firstOption.locator('span').first().textContent()

    // Press Enter to select
    await searchInput.press('Enter')

    // Dropdown should close
    await expect(searchInput).not.toBeVisible()

    // Trigger should show the selected option text
    const breadcrumb = page.locator('.bg-gray-50.rounded-lg')
    await expect(breadcrumb.locator('button').first()).toContainText(optionText!, { timeout: 5000 })
  })

  test('Escape closes dropdown without selecting', async ({ page }) => {
    await page.goto('/_admin/editor')
    await expect(page.locator('input[placeholder="Post title"]')).toBeVisible({ timeout: 10_000 })

    // Open space dropdown
    const spaceTrigger = page.locator('button', { hasText: 'Space...' }).first()
    await spaceTrigger.click()

    const searchInput = page.locator('input[placeholder="Search..."]')
    await expect(searchInput).toBeVisible({ timeout: 3000 })

    // Press Escape
    await searchInput.press('Escape')

    // Dropdown should close
    await expect(searchInput).not.toBeVisible()

    // Trigger should still show placeholder
    await expect(page.locator('button', { hasText: 'Space...' }).first()).toBeVisible()
  })

  test('click outside closes dropdown', async ({ page }) => {
    await page.goto('/_admin/editor')
    await expect(page.locator('input[placeholder="Post title"]')).toBeVisible({ timeout: 10_000 })

    // Open space dropdown
    const spaceTrigger = page.locator('button', { hasText: 'Space...' }).first()
    await spaceTrigger.click()

    const searchInput = page.locator('input[placeholder="Search..."]')
    await expect(searchInput).toBeVisible({ timeout: 3000 })

    // Click outside (on the title input)
    await page.locator('input[placeholder="Post title"]').click()

    // Dropdown should close
    await expect(searchInput).not.toBeVisible()
  })

  test('category dropdown is disabled until space is selected', async ({ page }) => {
    await page.goto('/_admin/editor')
    await expect(page.locator('input[placeholder="Post title"]')).toBeVisible({ timeout: 10_000 })

    // Category trigger should be disabled
    const categoryTrigger = page.locator('button', { hasText: 'Category...' }).first()
    await expect(categoryTrigger).toBeDisabled()

    // Select a space
    await pickSearchSelect(page, 'Space...', 'Example')

    // Now category should be enabled
    await expect(categoryTrigger).toBeEnabled({ timeout: 3000 })
  })

  test('shows checkmark on selected option', async ({ page }) => {
    await page.goto('/_admin/editor')
    await expect(page.locator('input[placeholder="Post title"]')).toBeVisible({ timeout: 10_000 })

    // Select a space
    await pickSearchSelect(page, 'Space...', 'Example')

    // Reopen the dropdown
    const spaceTrigger = page.locator('button', { hasText: 'Example' }).first()
    await spaceTrigger.click()

    // The selected option should have a checkmark icon
    const selectedOption = page.locator('.max-h-48 > div').filter({ hasText: 'Example' })
    await expect(selectedOption.locator('.i-carbon-checkmark')).toBeVisible()
  })
})
