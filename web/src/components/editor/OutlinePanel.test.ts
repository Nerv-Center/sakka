import { afterEach, beforeEach, describe, it, expect, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '../../i18n/locales/en.json'
import OutlinePanel from './OutlinePanel.vue'

const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })
beforeEach(() => { vi.spyOn(console, 'warn') })
afterEach(() => {
  try { expect(console.warn).not.toHaveBeenCalled() }
  finally { vi.restoreAllMocks() }
})

function makeWrapper(body: string, cursorLine = 1) {
  return mount(OutlinePanel, {
    props: { body, cursorLine },
    global: { plugins: [i18n] },
  })
}

describe('OutlinePanel — heading levels', () => {
  it('renders items at levels 1 through 6 with matching CSS classes', () => {
    // Pad with body content between headings so line numbers stay sane in fixtures.
    const body = '= H1\n== H2\n=== H3\n==== H4\n===== H5\n====== H6'
    const w = makeWrapper(body)
    const items = w.findAll('.item')
    expect(items).toHaveLength(6)
    expect(items[0]!.classes()).toContain('level-1')
    expect(items[1]!.classes()).toContain('level-2')
    expect(items[2]!.classes()).toContain('level-3')
    expect(items[3]!.classes()).toContain('level-4')
    expect(items[4]!.classes()).toContain('level-5')
    expect(items[5]!.classes()).toContain('level-6')
  })
})

describe('OutlinePanel — active path emphasis', () => {
  it('marks ancestors of the active item with in-path when cursor is in a deep heading', () => {
    // H1 at line 1, H2 at line 2, H3 at line 3 — put the cursor right on H3.
    const body = '= Top\n== Middle\n=== Leaf'
    const w = makeWrapper(body, 3)
    const items = w.findAll('.item')

    // Leaf is active.
    expect(items[2]!.classes()).toContain('active')
    expect(items[2]!.classes()).not.toContain('in-path')
    // Ancestors carry the in-path marker but NOT active.
    expect(items[0]!.classes()).toContain('in-path')
    expect(items[0]!.classes()).not.toContain('active')
    expect(items[1]!.classes()).toContain('in-path')
    expect(items[1]!.classes()).not.toContain('active')
  })

  it('only marks strictly-shallower ancestors, not sibling headings at the same level', () => {
    // Two h2s at lines 2 and 3, cursor inside the second one. The first h2 is
    // not an ancestor — it's a sibling — so it must NOT get the in-path mark.
    const body = '= Top\n== First sibling\n== Second sibling'
    const w = makeWrapper(body, 3)
    const items = w.findAll('.item')
    expect(items[2]!.classes()).toContain('active')
    expect(items[0]!.classes()).toContain('in-path') // h1 ancestor
    expect(items[1]!.classes()).not.toContain('in-path') // sibling, not ancestor
  })

  it('produces no in-path when nothing is active (cursor before first heading)', () => {
    const body = 'plain text before any heading\n= H1\n== H2'
    const w = makeWrapper(body, 1)
    const items = w.findAll('.item')
    expect(items.every(it => !it.classes().includes('in-path'))).toBe(true)
    expect(items.every(it => !it.classes().includes('active'))).toBe(true)
  })
})

describe('OutlinePanel — empty state', () => {
  it('shows the syntax-hint nudge when there are no headings', () => {
    const w = makeWrapper('just text\nno headings here')
    expect(w.find('.empty').exists()).toBe(true)
    expect(w.find('.empty-title').text()).toContain('No headings')
    // The hint includes a code-styled example so users see the heading syntax.
    const code = w.find('.empty-code')
    expect(code.exists()).toBe(true)
    expect(code.text()).toMatch(/^=\s/)
  })
})

describe('OutlinePanel — search/filter', () => {
  const body = '= Apples\n== Sliced\n== Whole\n= Bananas\n== Yellow\n== Green'

  it('renders all items and a search input when there are headings', () => {
    const w = makeWrapper(body)
    expect(w.findAll('.item')).toHaveLength(6)
    expect(w.find('input[type="search"]').exists()).toBe(true)
  })

  it('filters items by case-insensitive substring on the heading text', async () => {
    const w = makeWrapper(body)
    await w.find('input[type="search"]').setValue('banana')
    const items = w.findAll('.item')
    expect(items).toHaveLength(1)
    expect(items[0]!.text()).toBe('Bananas')
  })

  it('shows the no-matches empty state when filter has zero hits', async () => {
    const w = makeWrapper(body)
    await w.find('input[type="search"]').setValue('zzz nothing')
    expect(w.findAll('.item')).toHaveLength(0)
    expect(w.find('.empty-title').text()).toContain('No matches')
  })

  it('preserves the active marker when the active heading is in the filtered list', async () => {
    // Cursor on line 4 — active item is "Bananas" (line 4).
    const w = mount(OutlinePanel, {
      props: { body, cursorLine: 4 },
      global: { plugins: [i18n] },
    })
    await w.find('input[type="search"]').setValue('banana')
    const items = w.findAll('.item')
    expect(items).toHaveLength(1)
    expect(items[0]!.classes()).toContain('active')
  })

  it('Esc key clears the filter', async () => {
    const w = makeWrapper(body)
    const input = w.find('input[type="search"]')
    await input.setValue('apple')
    expect(w.findAll('.item')).toHaveLength(1)
    await input.trigger('keydown', { key: 'Escape' })
    expect(w.findAll('.item')).toHaveLength(6)
  })
})

describe('OutlinePanel — collapse/expand', () => {
  const body = '= Apples\n== Sliced\n== Whole\n= Bananas\n== Yellow\n== Green'

  it('renders chevrons only on headings that have children', () => {
    const w = makeWrapper(body)
    // Apples (line 1) and Bananas (line 4) have h2 children; the h2s don't.
    const items = w.findAll('.item')
    expect(items).toHaveLength(6)
    expect(items[0]!.find('.item-chevron').exists()).toBe(true)  // Apples
    expect(items[1]!.find('.item-chevron').exists()).toBe(false) // Sliced
    expect(items[2]!.find('.item-chevron').exists()).toBe(false) // Whole
    expect(items[3]!.find('.item-chevron').exists()).toBe(true)  // Bananas
    expect(items[4]!.find('.item-chevron').exists()).toBe(false) // Yellow
    expect(items[5]!.find('.item-chevron').exists()).toBe(false) // Green
  })

  it('clicking a parent chevron hides its children', async () => {
    const w = makeWrapper(body)
    expect(w.findAll('.item')).toHaveLength(6)
    // Collapse Apples.
    await w.findAll('.item')[0]!.find('.item-chevron').trigger('click')
    const after = w.findAll('.item').map(i => i.text())
    expect(after).toEqual(['Apples', 'Bananas', 'Yellow', 'Green'])
  })

  it('clicking the chevron does not jump-to-line (stopPropagation)', async () => {
    const w = makeWrapper(body)
    await w.findAll('.item')[0]!.find('.item-chevron').trigger('click')
    expect(w.emitted('jump-to-line')).toBeUndefined()
  })

  it('clicking elsewhere on a parent item still jumps to its line', async () => {
    const w = makeWrapper(body)
    await w.findAll('.item')[0]!.find('.item-text').trigger('click')
    expect(w.emitted('jump-to-line')?.[0]).toEqual([1])
  })

  it('search ignores collapse state — collapsed children show when matched', async () => {
    const w = makeWrapper(body)
    await w.findAll('.item')[0]!.find('.item-chevron').trigger('click')
    // Apples collapsed: Sliced/Whole hidden.
    expect(w.findAll('.item').map(i => i.text())).toEqual(['Apples', 'Bananas', 'Yellow', 'Green'])
    // Search for sliced — should reveal it despite collapse.
    await w.find('input[type="search"]').setValue('sliced')
    expect(w.findAll('.item').map(i => i.text())).toEqual(['Sliced'])
  })
})

describe('OutlinePanel — keyboard navigation', () => {
  const body = '= Apples\n== Sliced\n== Whole\n= Bananas\n== Yellow\n== Green'

  it('renders the items list with role=tree and items with role=treeitem', () => {
    const w = makeWrapper(body)
    expect(w.find('[role="tree"]').exists()).toBe(true)
    expect(w.findAll('[role="treeitem"]')).toHaveLength(6)
  })

  it('parent items expose aria-expanded; leaf items omit it', () => {
    const w = makeWrapper(body)
    const items = w.findAll('[role="treeitem"]')
    // Apples is a parent — aria-expanded="true" by default.
    expect(items[0]!.attributes('aria-expanded')).toBe('true')
    // Sliced is a leaf — no aria-expanded.
    expect(items[1]!.attributes('aria-expanded')).toBeUndefined()
  })

  it('ArrowDown advances focus through the visible items (first press moves to idx 0)', async () => {
    const w = makeWrapper(body)
    const tree = w.find('[role="tree"]')
    await tree.trigger('keydown', { key: 'ArrowDown' })
    expect(w.findAll('[role="treeitem"]')[0]!.attributes('tabindex')).toBe('0')
    await tree.trigger('keydown', { key: 'ArrowDown' })
    expect(w.findAll('[role="treeitem"]')[1]!.attributes('tabindex')).toBe('0')
  })

  it('ArrowUp moves focus back, ArrowUp on first item stays at first', async () => {
    const w = makeWrapper(body)
    const tree = w.find('[role="tree"]')
    await tree.trigger('keydown', { key: 'ArrowDown' })  // -> 0
    await tree.trigger('keydown', { key: 'ArrowDown' })  // -> 1
    await tree.trigger('keydown', { key: 'ArrowDown' })  // -> 2
    await tree.trigger('keydown', { key: 'ArrowUp' })    // -> 1
    expect(w.findAll('[role="treeitem"]')[1]!.attributes('tabindex')).toBe('0')
    await tree.trigger('keydown', { key: 'ArrowUp' })    // -> 0
    await tree.trigger('keydown', { key: 'ArrowUp' })    // already 0; stays
    expect(w.findAll('[role="treeitem"]')[0]!.attributes('tabindex')).toBe('0')
  })

  it('Home jumps to first, End jumps to last', async () => {
    const w = makeWrapper(body)
    const tree = w.find('[role="tree"]')
    await tree.trigger('keydown', { key: 'End' })
    expect(w.findAll('[role="treeitem"]')[5]!.attributes('tabindex')).toBe('0')
    await tree.trigger('keydown', { key: 'Home' })
    expect(w.findAll('[role="treeitem"]')[0]!.attributes('tabindex')).toBe('0')
  })

  it('Enter on a focused item emits jump-to-line for that line', async () => {
    const w = makeWrapper(body)
    const tree = w.find('[role="tree"]')
    await tree.trigger('keydown', { key: 'ArrowDown' })  // -> Apples (line 1)
    await tree.trigger('keydown', { key: 'ArrowDown' })  // -> Sliced (line 2)
    await tree.trigger('keydown', { key: 'Enter' })
    expect(w.emitted('jump-to-line')?.[0]).toEqual([2])
  })

  it('ArrowRight expands a collapsed parent; ArrowLeft collapses an expanded one', async () => {
    const w = makeWrapper(body)
    const tree = w.find('[role="tree"]')
    // Bring focus onto Apples (idx 0) first.
    await tree.trigger('keydown', { key: 'ArrowDown' })
    // ArrowLeft collapses Apples (an expanded parent).
    await tree.trigger('keydown', { key: 'ArrowLeft' })
    expect(w.findAll('.item')).toHaveLength(4)
    // ArrowRight expands again.
    await tree.trigger('keydown', { key: 'ArrowRight' })
    expect(w.findAll('.item')).toHaveLength(6)
  })
})
