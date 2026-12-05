import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { createMemoryHistory, createRouter } from 'vue-router'
import { deletePage, listPages, listPageTemplates, listSpaces } from '@/api/client'
import { listSidebars } from '@/api/sidebars'
import en from '@/i18n/locales/en.json'
import OptionSelect from '@/components/ui/OptionSelect.vue'
import PagesPage from './PagesPage.vue'

vi.mock('@/api/client', () => ({
  listPages: vi.fn(), listSpaces: vi.fn(), listPageTemplates: vi.fn(), createPage: vi.fn(),
  deletePage: vi.fn(), triggerBuild: vi.fn(),
}))
vi.mock('@/api/sidebars', () => ({ listSidebars: vi.fn(), createSidebar: vi.fn() }))
vi.mock('@/api/page-editor', () => ({ getPageEditorCatalog: vi.fn() }))

enableAutoUnmount(afterEach)
beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(listSpaces).mockResolvedValue([])
  vi.mocked(listPages).mockResolvedValue([{
    id: 1, title: 'Characters', slug: 'lostword-characters', mode: 'sections',
    layout: 'default', in_nav: true, nav_order: 0, created_at: 0, updated_at: 0,
  }])
  vi.mocked(listSidebars).mockResolvedValue([{
    slug: 'news-sidebar', title: 'News sidebar', revision: 2, published_revision: 2,
    targets: [{ kind: 'space', slug: 'yomoyama-news' }],
  }])
})

async function render() {
  const router = createRouter({ history: createMemoryHistory(), routes: [
    { path: '/admin/pages', component: PagesPage },
    { path: '/pages/:slug', component: { template: '<div>Page editor</div>' } },
    { path: '/admin/sidebars/:slug', component: { template: '<div>Sidebar editor</div>' } },
  ] })
  await router.push('/admin/pages')
  const wrapper = mount(PagesPage, { attachTo: document.body, global: {
    plugins: [router, createI18n({ legacy: false, locale: 'en', messages: { en } })],
  } })
  await flushPromises()
  return { wrapper, router }
}

// The popover reports a show or hide one task later, as the browser does.
const settle = async () => { await flushPromises(); await new Promise(resolve => setTimeout(resolve, 0)) }
const bodyRows = (w: Awaited<ReturnType<typeof render>>['wrapper']) => w.findAll('tbody tr[data-row-key]')
const rowOf = (w: Awaited<ReturnType<typeof render>>['wrapper'], text: string) => bodyRows(w).find(r => r.text().includes(text))!
// A title cell is a link with the path under it; join the two as the reader sees them.
const cells = (row: ReturnType<typeof rowOf>) => row.findAll('td').map(td => td.findAll('a, .font-mono').map(e => e.text()).join(' ') || td.text())

async function openRowMenu(row: ReturnType<typeof rowOf>, item: string) {
  await row.get('button.icon-btn').trigger('keydown', { key: 'ArrowDown' })
  await settle()
  await row.findAll('[role="menuitem"]').find(i => i.text() === item)!.trigger('keydown', { key: 'Enter' })
  await settle()
}

const pageRow = (over: Record<string, unknown>) => ({
  id: 1, title: 'Page', slug: 'page', mode: 'sections', layout: 'default',
  in_nav: false, nav_order: 0, created_at: 0, updated_at: 0, space: null, ...over,
})

describe('page count in the header', () => {
  it('shows no count while the lists load', async () => {
    vi.mocked(listPages).mockReturnValue(new Promise(() => {}))
    const { wrapper } = await render()
    expect(wrapper.find('[data-testid="page-header-count"]').exists()).toBe(false)
  })

  it('shows no count when the lists fail to load', async () => {
    vi.mocked(listPages).mockRejectedValue(new Error('boom'))
    const { wrapper } = await render()
    expect(wrapper.find('[data-testid="page-header-count"]').exists()).toBe(false)
  })

  it('shows the count once the lists have loaded', async () => {
    const { wrapper } = await render()
    expect(wrapper.get('[data-testid="page-header-count"]').text()).toBe('1 page')
  })
})

describe('Pages lists', () => {
  it('shows both tabs with their unfiltered counts', async () => {
    const { wrapper } = await render()
    const tabs = wrapper.findAll('[role="tab"]')
    expect(tabs.map(tab => tab.text())).toEqual(['Pages 1', 'Shared sidebars 1'])
    expect(wrapper.get('#pages-tab').attributes('aria-selected')).toBe('true')
    await wrapper.get('[data-testid="sidebars-tab"]').trigger('click')
    await flushPromises()
    expect(wrapper.get('#sidebars-tab').attributes('aria-selected')).toBe('true')
    expect(wrapper.text()).toContain('1 shared sidebar')
  })

  it('moves between both tabs with the arrow keys', async () => {
    const { wrapper } = await render()
    ;(wrapper.get('#pages-tab').element as HTMLElement).focus()
    await wrapper.get('#pages-tab').trigger('keydown', { key: 'ArrowLeft' })
    await flushPromises()
    expect(wrapper.get('#sidebars-tab').attributes('aria-selected')).toBe('true')
    expect(document.activeElement?.id).toBe('sidebars-tab')
    await wrapper.get('#sidebars-tab').trigger('keydown', { key: 'ArrowRight' })
    await flushPromises()
    expect(wrapper.get('#pages-tab').attributes('aria-selected')).toBe('true')
    expect(document.activeElement?.id).toBe('pages-tab')
  })

  it('lists one row per page with title and path, space, mode and navigation, and no badges', async () => {
    vi.mocked(listSpaces).mockResolvedValue([{ slug: 'circle', name: 'Circle' }] as never)
    vi.mocked(listPages).mockResolvedValue([
      pageRow({ id: 1, title: 'Characters', slug: 'lostword-characters', mode: 'sections', in_nav: true, space: 'circle' }),
      pageRow({ id: 2, title: 'About', slug: 'about', mode: 'code', in_nav: false, space: null }),
    ] as never)
    const { wrapper } = await render()
    expect(wrapper.text()).toContain('2 pages')
    expect(wrapper.findAll('thead th').map(th => th.text())).toEqual(['Title', 'Space', 'Mode', 'In navigation', ''])
    expect(bodyRows(wrapper)).toHaveLength(2)
    expect(cells(rowOf(wrapper, 'About')).slice(0, 4)).toEqual(['About /about', 'No space', 'Code', 'No'])
    expect(cells(rowOf(wrapper, 'Characters')).slice(0, 4)).toEqual(['Characters /lostword-characters', 'Circle', 'Sections', 'Yes'])
    expect(wrapper.find('.badge').exists()).toBe(false)
  })

  it('sorts by title ascending', async () => {
    vi.mocked(listPages).mockResolvedValue([pageRow({ id: 1, title: 'Zebra', slug: 'z' }), pageRow({ id: 2, title: 'Apple', slug: 'a' })] as never)
    const { wrapper } = await render()
    expect(bodyRows(wrapper).map(r => r.get('a').text())).toEqual(['Apple', 'Zebra'])
  })

  it('opens Delete from the row menu in a confirmation and deletes only after Confirm', async () => {
    const { wrapper, router } = await render()
    const link = wrapper.get('a[href="/pages/lostword-characters"]')
    expect(link.find('button').exists()).toBe(false)
    expect(wrapper.find('button[aria-label="Delete page: Characters"]').exists()).toBe(false)
    await openRowMenu(rowOf(wrapper, 'Characters'), 'Delete page')
    expect(router.currentRoute.value.path).toBe('/admin/pages')
    expect(document.querySelector('dialog')?.textContent).toContain('lostword-characters')
    expect(deletePage).not.toHaveBeenCalled()
    ;(document.querySelector('[data-testid="confirm-modal-cancel"]') as HTMLButtonElement).click()
    await settle()
    expect(document.querySelector('dialog')).toBeNull()
    expect(deletePage).not.toHaveBeenCalled()

    await openRowMenu(rowOf(wrapper, 'Characters'), 'Delete page')
    ;(document.querySelector('[data-testid="confirm-modal-confirm"]') as HTMLButtonElement).click()
    await settle()
    expect(deletePage).toHaveBeenCalledWith('lostword-characters')
    expect(wrapper.text()).not.toContain('Characters')
  })

  it('opens the page editor from the row menu', async () => {
    const { wrapper, router } = await render()
    await openRowMenu(rowOf(wrapper, 'Characters'), 'Open')
    expect(router.currentRoute.value.path).toBe('/pages/lostword-characters')
  })

  it.each([
    ['/pages/lostword-characters', 'Characters'],
    ['/admin/sidebars/news-sidebar', 'News sidebar'],
  ])('opens the editor through its normal link: %s', async (path, title) => {
    const { wrapper, router } = await render()
    if (path.includes('sidebars')) await wrapper.get('[data-testid="sidebars-tab"]').trigger('click')
    await flushPromises()
    const link = wrapper.get(`a[href="${path}"]`)
    expect(link.text()).toContain(title)
    await link.trigger('click')
    await flushPromises()
    expect(router.currentRoute.value.path).toBe(path)
  })

  it('shows the sidebars with their assignment and publication status and no row menu', async () => {
    const { wrapper } = await render()
    await wrapper.get('[data-testid="sidebars-tab"]').trigger('click')
    await flushPromises()
    expect(wrapper.findAll('thead th').map(th => th.text())).toEqual(['Title', 'Used on', 'Status'])
    expect(cells(bodyRows(wrapper)[0]!)).toEqual(['News sidebar', 'yomoyama-news', 'Published'])
    expect(wrapper.find('button.icon-btn').exists()).toBe(false)
  })

  it('shows the existing empty states for both lists', async () => {
    vi.mocked(listPages).mockResolvedValue([])
    vi.mocked(listSidebars).mockResolvedValue([])
    const { wrapper } = await render()
    expect(wrapper.text()).toContain('No pages yet.')
    await wrapper.get('[data-testid="sidebars-tab"]').trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('No shared sidebars')
    expect(wrapper.findAll('a')).toHaveLength(0)
  })
})

describe('Large Pages inventory', () => {
  it('paginates without losing late matches and resets pagination on search', async () => {
    vi.mocked(listPages).mockResolvedValue(Array.from({ length: 900 }, (_, i) => pageRow({
      id: i, title: `Page ${String(i).padStart(3, '0')}`, slug: `page-${i}`, space: i === 899 ? 'last-space' : null,
    })) as never)
    const { wrapper } = await render()
    expect(wrapper.findAll('a[href^="/pages/"]')).toHaveLength(25)
    const next = () => wrapper.findAll('button').find(b => b.text() === '→')!
    await next().trigger('click')
    expect(wrapper.find('a[href="/pages/page-25"]').exists()).toBe(true)
    const search = wrapper.get('input[type="search"], input[placeholder*="Search"]')
    await search.setValue('page-899')
    expect(wrapper.findAll('a[href^="/pages/"]')).toHaveLength(1)
    expect(wrapper.text()).toContain('Page 899')
    await search.setValue('missing-page')
    expect(wrapper.text()).toContain('No pages found')
    await wrapper.get('[data-testid="clear-page-search"]').trigger('click')
    expect(wrapper.findAll('a[href^="/pages/"]')).toHaveLength(25)
  })

  it('returns to the first table page when the only row on the last page is deleted', async () => {
    vi.mocked(listPages).mockResolvedValue(Array.from({ length: 26 }, (_, i) => pageRow({
      id: i, title: `Page ${String(i).padStart(2, '0')}`, slug: `page-${i}`,
    })) as never)
    const { wrapper } = await render()
    await wrapper.findAll('button').find(b => b.text() === '→')!.trigger('click')
    expect(bodyRows(wrapper)).toHaveLength(1)
    await openRowMenu(bodyRows(wrapper)[0]!, 'Delete page')
    ;(document.querySelector('[data-testid="confirm-modal-confirm"]') as HTMLButtonElement).click()
    await settle()
    expect(deletePage).toHaveBeenCalledWith('page-25')
    expect(bodyRows(wrapper)).toHaveLength(25)
    expect(wrapper.text()).not.toContain('No pages yet')
  })

  it('filters both tabs by the Space filter, including unassigned pages', async () => {
    vi.mocked(listSpaces).mockResolvedValue([{ slug: 'circle', name: 'Circle' }] as never)
    vi.mocked(listPages).mockResolvedValue([
      pageRow({ id: 1, title: 'Linked', slug: 'unrelated-url', space: 'circle' }),
      pageRow({ id: 2, title: 'Unassigned', slug: 'circle-home', space: null }),
    ] as never)
    vi.mocked(listSidebars).mockResolvedValue([
      { slug: 'in-space', title: 'In space', revision: 1, published_revision: null, targets: [{ kind: 'space', slug: 'circle' }] },
      { slug: 'on-page', title: 'On page', revision: 1, published_revision: null, targets: [{ kind: 'page', slug: 'circle-home' }] },
    ] as never)
    const { wrapper } = await render()
    const filter = wrapper.getComponent(OptionSelect)
    expect((filter.props('options') as { value: string; label: string }[])).toEqual([
      { value: '', label: 'All spaces' }, { value: '__none__', label: 'No space' }, { value: 'circle', label: 'Circle' },
    ])
    filter.vm.$emit('update:modelValue', 'circle')
    await flushPromises()
    expect(wrapper.findAll('a[href^="/pages/"]').map(a => a.attributes('href'))).toEqual(['/pages/unrelated-url'])
    filter.vm.$emit('update:modelValue', '__none__')
    await flushPromises()
    expect(wrapper.findAll('a[href^="/pages/"]').map(a => a.attributes('href'))).toEqual(['/pages/circle-home'])

    await wrapper.get('[data-testid="sidebars-tab"]').trigger('click')
    await flushPromises()
    expect(wrapper.findAll('a[href^="/admin/sidebars/"]').map(a => a.attributes('href'))).toEqual(['/admin/sidebars/on-page'])
    wrapper.getComponent(OptionSelect).vm.$emit('update:modelValue', 'circle')
    await flushPromises()
    expect(wrapper.findAll('a[href^="/admin/sidebars/"]').map(a => a.attributes('href'))).toEqual(['/admin/sidebars/in-space'])
  })

  it('keeps loading failures distinct from an empty list and allows retry', async () => {
    vi.mocked(listPages).mockRejectedValueOnce(new Error('Network unavailable')).mockResolvedValueOnce([])
    const { wrapper } = await render()
    expect(wrapper.text()).not.toContain('No pages yet')
    expect(wrapper.text()).toContain('Network unavailable')
    await wrapper.get('[data-testid="retry-pages"]').trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('No pages yet')
  })
})

describe('New page dialog', () => {
  // The dialog sits on the admin surface, which is near-white in the light
  // scheme, so fixed white text (text-white/50) cannot be read there.
  it('colours its labels and the path prefix with the muted admin text token', async () => {
    vi.mocked(listPageTemplates).mockResolvedValue([
      { id: 'blank-block', name: 'Blank page', mode: 'block', layout: 'default' },
    ])
    const { wrapper } = await render()
    await wrapper.findAll('button').find(b => b.text() === 'New page')!.trigger('click')
    await flushPromises()

    const dialog = document.querySelector('dialog')!
    expect(dialog.querySelector('h2')?.textContent).toBe('New page')
    const labels = Array.from(dialog.querySelectorAll('label'))
    expect(labels.map(label => label.textContent)).toEqual(['Title', 'URL path', 'Template'])
    const prefix = Array.from(dialog.querySelectorAll('span')).find(span => span.textContent === '/')
    expect(prefix, 'path prefix').toBeDefined()
    for (const el of [...labels, prefix!]) {
      expect(Array.from(el.classList), `<${el.tagName.toLowerCase()}> ${el.textContent}`).toContain('text-admin-muted')
    }

    const white = Array.from(dialog.querySelectorAll('*'))
      .filter(el => Array.from(el.classList).some(c => /(^|:)text-white/.test(c)))
    expect(white.map(el => el.outerHTML)).toEqual([])
  })

  it('picks the template with the shared select', async () => {
    vi.mocked(listPageTemplates).mockResolvedValue([
      { id: 'blank-block', name: 'Blank page', mode: 'block', layout: 'default' },
      { id: 'blank-code', name: 'Code page', mode: 'code', layout: 'default' },
    ])
    const { wrapper } = await render()
    await wrapper.findAll('button').find(b => b.text() === 'New page')!.trigger('click')
    await flushPromises()
    expect(document.querySelector('dialog select')).toBeNull()
    const select = wrapper.findAllComponents(OptionSelect).find(c => c.props('options').some((o: { value: string }) => o.value === 'blank-code'))!
    expect(select.props('modelValue')).toBe('blank-block')
    expect(select.props('options')).toEqual([{ value: 'blank-block', label: 'Blank page' }, { value: 'blank-code', label: 'Code page' }])
    expect(select.props('clearable')).toBe(false)
  })
})
