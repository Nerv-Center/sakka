import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { listCategories, listSpaces, listTrash } from '@/api/client'
import { destroyTrashedPost, restoreTrashedPost } from '@/api/trash-actions'
import en from '@/i18n/locales/en.json'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import DataTableToolbar from '@/components/ui/DataTableToolbar.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import OptionSelect from '@/components/ui/OptionSelect.vue'
import TrashPage from './TrashPage.vue'

vi.mock('@/api/client', () => ({ listTrash: vi.fn(), listSpaces: vi.fn(), listCategories: vi.fn() }))
vi.mock('@/api/trash-actions', () => ({
  restoreTrashedPost: vi.fn(),
  destroyTrashedPost: vi.fn(),
  trashedPostKey: (p: { space: string; category: string; slug: string }) => `legacy:${p.space}/${p.category}/${p.slug}`,
}))
enableAutoUnmount(afterEach)

const post = (slug: string, space: string, category: string) => ({
  slug, title: `Title ${slug}`, date: '2026-01-01', tags: [], draft: false, space, category, deleted_at: '2026-12-01T10:00:00Z',
})
const trash = [post('one', 'blog', 'tech'), post('two', 'wiki', 'guides')]

// The popover reports a show or hide one task later, as the browser does.
const settle = async () => { await flushPromises(); await new Promise(resolve => setTimeout(resolve, 0)) }

function stubViewport(narrow: boolean) {
  window.matchMedia = ((query: string) => ({
    matches: narrow && query.includes('max-width'), media: query,
    addEventListener: () => {}, removeEventListener: () => {},
    addListener: () => {}, removeListener: () => {}, dispatchEvent: () => false, onchange: null,
  })) as unknown as typeof window.matchMedia
}

beforeEach(() => {
  vi.clearAllMocks()
  stubViewport(false)
  vi.mocked(listTrash).mockResolvedValue(trash as never)
  vi.mocked(listSpaces).mockResolvedValue([{ slug: 'blog', name: 'The Blog' }, { slug: 'wiki', name: 'Team Wiki' }] as never)
  vi.mocked(listCategories).mockImplementation(async (space: string) => (
    space === 'blog' ? [{ slug: 'tech', name: 'Technology' }] : [{ slug: 'guides', name: 'How-to guides' }]
  ) as never)
  vi.mocked(restoreTrashedPost).mockResolvedValue({})
  vi.mocked(destroyTrashedPost).mockResolvedValue({})
})

async function render(errorHandler?: (error: unknown) => void) {
  const wrapper = mount(TrashPage, {
    attachTo: document.body,
    global: {
      plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
      ...(errorHandler ? { config: { errorHandler } } : {}),
    },
  })
  await settle()
  return wrapper
}
const rowOf = (w: Awaited<ReturnType<typeof render>>, slug: string) => w.findAll('tbody tr').find(r => r.text().includes(`Title ${slug}`))!

describe('Trash list states', () => {
  it('shows loading without a count or filters before the request completes', async () => {
    vi.mocked(listTrash).mockReturnValueOnce(new Promise(() => {}))
    const w = await render()

    expect(w.text()).toContain('Loading trash...')
    expect(w.find('[data-testid="page-header-count"]').exists()).toBe(false)
    expect(w.findComponent(OptionSelect).exists()).toBe(false)
    expect(w.text()).not.toContain('Trash is empty.')
  })

  it('shows the request error without a count, filters, or empty message', async () => {
    vi.mocked(listTrash).mockRejectedValueOnce(new Error('Could not load trash.'))
    const w = await render()

    expect(w.getComponent(ErrorBanner).text()).toContain('Could not load trash.')
    expect(w.find('[data-testid="page-header-count"]').exists()).toBe(false)
    expect(w.findComponent(OptionSelect).exists()).toBe(false)
    expect(w.text()).not.toContain('Trash is empty.')
    expect(w.text()).not.toContain('Loading trash...')
  })

  it('shows a zero count and the empty message after a successful empty request', async () => {
    vi.mocked(listTrash).mockResolvedValueOnce([])
    const w = await render()

    expect(w.get('[data-testid="page-header-count"]').text()).toBe('0 items')
    expect(w.text()).toContain('Trash is empty.')
    expect(w.findComponent(ErrorBanner).exists()).toBe(false)
  })

  it('keeps the count and rows when a restore fails after loading', async () => {
    vi.mocked(restoreTrashedPost).mockRejectedValueOnce(new Error('Could not restore this post.'))
    const w = await render()
    await rowOf(w, 'one').findAll('button').find(b => b.text() === 'Restore')!.trigger('click')
    await settle()

    expect(w.getComponent(ErrorBanner).text()).toContain('Could not restore this post.')
    expect(w.get('[data-testid="page-header-count"]').text()).toBe('2 items')
    expect(w.findAll('tbody tr')).toHaveLength(2)
    expect(w.findComponent(OptionSelect).exists()).toBe(true)
  })
})

describe('Trash row actions', () => {
  it('labels Restore on the row and restores that row', async () => {
    const w = await render()
    const row = rowOf(w, 'one')
    const restore = row.findAll('button').find(b => b.text() === 'Restore')!
    expect(restore.classes()).toContain('btn-secondary')
    await restore.trigger('click')
    await settle()
    expect(restoreTrashedPost).toHaveBeenCalledTimes(1)
    expect(vi.mocked(restoreTrashedPost).mock.calls[0]![0]).toMatchObject({ slug: 'one' })
    expect(w.text()).not.toContain('Title one')
  })

  it('confirms before deleting permanently from the row menu, and Cancel deletes nothing', async () => {
    const w = await render()
    const row = rowOf(w, 'one')
    await row.get('button.icon-btn').trigger('keydown', { key: 'ArrowDown' })
    await settle()
    const item = row.findAll('[role="menuitem"]').find(i => i.text() === 'Delete permanently')!
    await item.trigger('keydown', { key: 'Enter' })
    await settle()
    expect(document.body.textContent).toContain("Permanently delete 'Title one'?")
    expect(destroyTrashedPost).not.toHaveBeenCalled()

    ;(document.body.querySelector('[data-testid="confirm-modal-cancel"]') as HTMLElement).click()
    await settle()
    expect(document.body.textContent).not.toContain("Permanently delete 'Title one'?")
    expect(destroyTrashedPost).not.toHaveBeenCalled()
    expect(w.text()).toContain('Title one')
  })

  it('deletes the row only after Confirm', async () => {
    const w = await render()
    const row = rowOf(w, 'two')
    await row.get('button.icon-btn').trigger('keydown', { key: 'ArrowDown' })
    await settle()
    await row.findAll('[role="menuitem"]').find(i => i.text() === 'Delete permanently')!.trigger('keydown', { key: 'Enter' })
    await settle()
    expect(destroyTrashedPost).not.toHaveBeenCalled()
    ;(document.body.querySelector('[data-testid="confirm-modal-confirm"]') as HTMLElement).click()
    await settle()
    expect(destroyTrashedPost).toHaveBeenCalledTimes(1)
    expect(vi.mocked(destroyTrashedPost).mock.calls[0]![0]).toMatchObject({ slug: 'two' })
    expect(w.text()).not.toContain('Title two')
  })
})

describe('Trash bulk actions', () => {
  it.each([
    { label: 'Restore', action: restoreTrashedPost, needsConfirmation: false },
    { label: 'Delete permanently', action: destroyTrashedPost, needsConfirmation: true },
  ])('$label keeps only failed and unprocessed posts selected for retry', async ({ label, action, needsConfirmation }) => {
    vi.mocked(listTrash).mockResolvedValueOnce([...trash, post('three', 'blog', 'tech')])
    const failure = new Error('Could not process the second post.')
    vi.mocked(action).mockResolvedValueOnce({}).mockRejectedValueOnce(failure)
    const errorHandler = vi.fn()
    const w = await render(errorHandler)

    async function clickBulkAction() {
      const buttons = [...document.body.querySelectorAll<HTMLButtonElement>('.fixed.bottom-6 button')]
      buttons.find(button => button.textContent?.trim() === label)!.click()
      await settle()
    }

    async function confirmDelete() {
      document.body.querySelector<HTMLButtonElement>('[data-testid="confirm-modal-confirm"]')!.click()
      await settle()
    }

    await w.get('thead input[type="checkbox"]').setValue(true)
    await clickBulkAction()
    if (needsConfirmation) {
      expect(w.getComponent(ConfirmModal).props('title')).toBe('Delete 3 posts permanently')
      await confirmDelete()
    }

    expect(vi.mocked(action).mock.calls.map(([post]) => post.slug)).toEqual(['one', 'two'])
    expect(w.getComponent(ErrorBanner).text()).toContain(failure.message)
    expect(w.get('[data-testid="page-header-count"]').text()).toBe('2 items')
    expect(w.text()).not.toContain('Title one')
    expect(rowOf(w, 'two').get<HTMLInputElement>('input[type="checkbox"]').element.checked).toBe(true)
    expect(rowOf(w, 'three').get<HTMLInputElement>('input[type="checkbox"]').element.checked).toBe(true)
    expect(w.getComponent(DataTableToolbar).props('selectedCount')).toBe(2)

    if (needsConfirmation) {
      expect(w.getComponent(ConfirmModal).props('title')).toBe('Delete 2 posts permanently')
      await confirmDelete()
    } else {
      await clickBulkAction()
    }

    expect(vi.mocked(action).mock.calls.map(([post]) => post.slug)).toEqual(['one', 'two', 'two', 'three'])
    expect(w.get('[data-testid="page-header-count"]').text()).toBe('0 items')
    expect(w.getComponent(DataTableToolbar).props('selectedCount')).toBe(0)
    expect(w.findComponent(ConfirmModal).exists()).toBe(false)
    expect(w.findComponent(ErrorBanner).exists()).toBe(false)
    expect(errorHandler).not.toHaveBeenCalled()
  })
})

describe('Trash space filter', () => {
  it('is the shared select with All spaces first and filters the rows', async () => {
    const w = await render()
    const filter = w.getComponent(OptionSelect)
    expect(filter.props('options')).toEqual([
      { value: '', label: 'All spaces' }, { value: 'wiki', label: 'Team Wiki' }, { value: 'blog', label: 'The Blog' },
    ])
    filter.vm.$emit('update:modelValue', 'wiki')
    await settle()
    expect(w.text()).toContain('Title two')
    expect(w.text()).not.toContain('Title one')
    filter.vm.$emit('update:modelValue', '')
    await settle()
    expect(w.text()).toContain('Title one')
  })
})

describe('Trash location', () => {
  it('shows space and category names with the slug path in the title', async () => {
    const w = await render()
    const cell = rowOf(w, 'one').findAll('td').find(td => td.text() === 'The Blog / Technology')!
    expect(cell.attributes('title')).toBe('blog/tech')
    expect(cell.classes()).not.toContain('font-mono')
  })

  it('falls back to the category slug when its lookup fails, without an error banner', async () => {
    vi.mocked(listCategories).mockImplementation(async (space: string) => {
      if (space === 'wiki') throw new Error('gone')
      return [{ slug: 'tech', name: 'Technology' }] as never
    })
    const w = await render()
    expect(rowOf(w, 'two').text()).toContain('Team Wiki / guides')
    expect(rowOf(w, 'one').text()).toContain('The Blog / Technology')
    expect(w.text()).toContain('Title two')
    expect(w.find('[role="alert"]').exists()).toBe(false)
  })

  it('falls back to slugs for both when the space list fails', async () => {
    vi.mocked(listSpaces).mockRejectedValue(new Error('down'))
    const w = await render()
    expect(rowOf(w, 'one').text()).toContain('blog / Technology')
    expect(w.find('[role="alert"]').exists()).toBe(false)
  })
})

describe('Trash button colours', () => {
  const noFixedColours = (html: string) => expect(html).not.toMatch(/bg-(emerald|red)-/)

  it('draws the bulk buttons with the shared classes', async () => {
    const w = await render()
    await rowOf(w, 'one').get('input[type="checkbox"]').setValue(true)
    await settle()
    // The bulk bar is teleported to the body.
    const bar = document.body.querySelector('.fixed.bottom-6')!
    const buttons = [...bar.querySelectorAll('button')]
    expect(buttons.find(b => b.textContent?.trim() === 'Restore')!.classList.contains('btn-secondary')).toBe(true)
    expect(buttons.find(b => b.textContent?.trim() === 'Delete permanently')!.classList.contains('btn-danger')).toBe(true)
    expect(bar.innerHTML).not.toMatch(/bg-(emerald|red)-/)
    noFixedColours(w.html())
  })

  it('draws the card buttons with the shared classes and shows names in the card', async () => {
    stubViewport(true)
    const w = await render()
    const card = w.findAll('.data-card').find(c => c.text().includes('Title one'))!
    expect(card.findAll('button').find(b => b.text() === 'Restore')!.classes()).toContain('btn-secondary')
    expect(card.findAll('button').find(b => b.text() === 'Delete')!.classes()).toContain('btn-danger')
    expect(card.text()).toContain('The Blog / Technology')
    noFixedColours(w.html())
  })
})
