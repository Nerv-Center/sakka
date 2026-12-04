/**
 * LSP hover docs — @heavy E2E regression.
 *
 * tinymist sends hover docs as Markdown in plain strings. The Typst editor
 * must show them formatted: a function's hover splits into its signature and
 * Docs, Examples and Params tabs, and Markdown in a doc comment is rendered,
 * not shown as raw text.
 */
import { test, expect, type Page } from './fixtures'
import { ensureNotesSpace, seedPost, deletePost } from './_helpers'

const SPACE = 'lsp-hover-e2e'
const CATEGORY = 'general'
const SLUG = `lsp-hover-${Date.now()}-${process.pid}`
const CALLS = '#greet("x") and #text(red)[hi]'

/**
 * Moves the mouse over the first character of `word` on the editor line that
 * starts with `linePrefix` until the language server answers with a hover.
 * The first hovers can come before tinymist is ready and return nothing.
 */
async function hover(page: Page, linePrefix: string, word: string) {
  const docs = page.locator('.cm-tooltip .documentation')
  await expect(async () => {
    const point = await page.evaluate(([prefix, target]) => {
      const line = Array.from(document.querySelectorAll('.cm-line')).find(element => element.textContent?.startsWith(prefix))
      const offset = line?.textContent?.indexOf(target) ?? -1
      if (!line || offset < 0) return null
      const walker = document.createTreeWalker(line, NodeFilter.SHOW_TEXT)
      let seen = 0
      for (let node = walker.nextNode(); node; node = walker.nextNode()) {
        const length = node.textContent?.length ?? 0
        if (offset < seen + length) {
          const range = document.createRange()
          range.setStart(node, offset - seen)
          range.setEnd(node, offset - seen + 1)
          const rect = range.getBoundingClientRect()
          return { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 }
        }
        seen += length
      }
      return null
    }, [linePrefix, word] as const)
    expect(point).not.toBeNull()
    await page.mouse.move(0, 0)
    await page.mouse.move(point!.x, point!.y)
    await expect(docs).toBeVisible({ timeout: 3_000 })
  }).toPass({ timeout: 60_000 })
  return docs
}

test.describe('LSP hover docs', { tag: '@heavy' }, () => {
  test.describe.configure({ mode: 'serial' })

  test.beforeAll(async () => {
    await ensureNotesSpace(SPACE, 'LSP Hover E2E')
    await seedPost(SLUG, 'LSP Hover', {
      space: SPACE,
      category: CATEGORY,
      body: [
        '/// Greets *someone*, see #link("https://example.com")[the docs].',
        '#let greet(name) = [Hello #name]',
        '',
        CALLS,
        '',
      ].join('\n'),
    })
  })

  test.afterAll(async () => {
    await deletePost(SLUG, { space: SPACE, category: CATEGORY })
  })

  test.beforeEach(async ({ page }) => {
    await page.goto(`/_kanri/write/${SPACE}/${CATEGORY}/${SLUG}`)
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 30_000 })
  })

  test('a built-in function hover shows its signature and Docs, Examples and Params tabs', async ({ page }) => {
    const docs = await hover(page, CALLS, 'text(')
    await expect(docs.locator('.tt-sig')).toContainText('text(')
    await expect(docs.locator('.tt-tab')).toHaveText(['Docs', 'Examples', 'Params'])
    await expect(docs).not.toContainText('```')
  })

  test('a doc comment shows its Markdown formatted', async ({ page }) => {
    const docs = await hover(page, CALLS, 'greet')
    await expect(docs.locator('strong')).toHaveText('someone')
    await expect(docs.getByRole('link', { name: 'the docs' })).toHaveAttribute('href', 'https://example.com')
    await expect(docs).not.toContainText('*')
  })
})
