import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { createMemoryHistory, createRouter } from 'vue-router'
import { deletePage, listPages, listPageTemplates, listSpaces } from '@/api/client'
import { listSidebars } from '@/api/sidebars'
import en from '@/i18n/locales/en.json'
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

describe('Pages lists', () => {
  it('wraps arrow navigation between both tabs', async () => {
    const { wrapper } = await render()
    await wrapper.get('#pages-tab').trigger('keydown', { key: 'ArrowLeft' })
    expect(wrapper.get('#sidebars-tab').attributes('aria-selected')).toBe('true')
    expect(document.activeElement?.id).toBe('sidebars-tab')
    await wrapper.get('#sidebars-tab').trigger('keydown', { key: 'ArrowRight' })
    expect(wrapper.get('#pages-tab').attributes('aria-selected')).toBe('true')
    expect(document.activeElement?.id).toBe('pages-tab')
  })

  it('keeps the delete action outside page navigation and names its target', async () => {
    const { wrapper, router } = await render()
    const link = wrapper.get('a[href="/pages/lostword-characters"]')
    expect(link.find('button').exists()).toBe(false)
    const remove = wrapper.get('button[aria-label="Delete page: Characters"]')
    await remove.trigger('click')
    await flushPromises()
    expect(router.currentRoute.value.path).toBe('/admin/pages')
    expect(document.querySelector('[role="dialog"]')?.textContent).toContain('lostword-characters')
    expect(deletePage).not.toHaveBeenCalled()
    ;(document.querySelector('[data-testid="confirm-modal-cancel"]') as HTMLButtonElement).click()
    await flushPromises()
    expect(document.querySelector('[role="dialog"]')).toBeNull()
  })

  it.each([
    ['/pages/lostword-characters', 'Characters'],
    ['/admin/sidebars/news-sidebar', 'News sidebar'],
  ])('opens the editor through its normal link: %s', async (path, title) => {
    const { wrapper, router } = await render()
    if (path.includes('sidebars')) await wrapper.get('[data-testid="sidebars-tab"]').trigger('click')
    const link = wrapper.get(`a[href="${path}"]`)
    expect(link.text()).toContain(title)
    await link.trigger('click')
    await flushPromises()
    expect(router.currentRoute.value.path).toBe(path)
  })

  it('retains assignment and publication details', async () => {
    const { wrapper } = await render()
    await wrapper.get('[data-testid="sidebars-tab"]').trigger('click')
    const sidebar = wrapper.get('a[href="/admin/sidebars/news-sidebar"]')
    expect(sidebar.text()).toContain('Used on: yomoyama-news')
    expect(sidebar.text()).toContain('Published')
  })

  it('shows the existing empty states for both lists', async () => {
    vi.mocked(listPages).mockResolvedValue([])
    vi.mocked(listSidebars).mockResolvedValue([])
    const { wrapper } = await render()
    expect(wrapper.text()).toContain('No pages yet. Create one to get started.')
    await wrapper.get('[data-testid="sidebars-tab"]').trigger('click')
    expect(wrapper.text()).toContain('No shared sidebars')
    expect(wrapper.findAll('a')).toHaveLength(0)
  })
})

describe('Large Pages inventory', () => {
  it('paginates without losing late matches and resets pagination on search', async () => {
    vi.mocked(listPages).mockResolvedValue(Array.from({ length: 900 }, (_, i) => ({
      id: i, title: `Page ${i}`, slug: `page-${i}`, mode: 'sections', layout: 'default',
      in_nav: false, nav_order: 0, created_at: 0, updated_at: 0, space: i === 899 ? 'last-space' : null,
    })))
    const { wrapper } = await render()
    expect(wrapper.findAll('a[href^="/pages/"]')).toHaveLength(25)
    await wrapper.get('button[aria-label="Next page"]').trigger('click')
    expect(wrapper.find('a[href="/pages/page-25"]').exists()).toBe(true)
    await wrapper.get('input[aria-label="Search pages…"]').setValue('page-899')
    expect(wrapper.findAll('a[href^="/pages/"]')).toHaveLength(1)
    expect(wrapper.text()).toContain('Page 899')
    expect(wrapper.get('button[aria-label="Next page"]').attributes('disabled')).toBeDefined()
    await wrapper.get('input[aria-label="Search pages…"]').setValue('missing-page')
    expect(wrapper.text()).toContain('No pages found')
    await wrapper.get('[data-testid="clear-page-search"]').trigger('click')
    expect(wrapper.findAll('a[href^="/pages/"]')).toHaveLength(25)
  })

  it('filters by the saved space, including unassigned pages', async () => {
    vi.mocked(listPages).mockResolvedValue([
      { id: 1, title: 'Linked', slug: 'unrelated-url', mode: 'sections', layout: 'default', in_nav: false, nav_order: 0, created_at: 0, updated_at: 0, space: 'circle' },
      { id: 2, title: 'Unassigned', slug: 'circle-home', mode: 'block', layout: 'default', in_nav: false, nav_order: 0, created_at: 0, updated_at: 0, space: null },
    ])
    const { wrapper } = await render()
    await wrapper.get('[data-testid="page-space-filter"]').trigger('click')
    await wrapper.get('[role="option"][data-space="circle"]').trigger('click')
    expect(wrapper.get('[data-testid="page-space-filter"]').attributes('aria-label')).toBe('Filter by space: circle')
    expect(wrapper.findAll('a[href^="/pages/"]').map(a => a.attributes('href'))).toEqual(['/pages/unrelated-url'])
    await wrapper.get('[data-testid="page-space-filter"]').trigger('click')
    await wrapper.get('[role="option"][data-space="__none__"]').trigger('click')
    expect(wrapper.findAll('a[href^="/pages/"]').map(a => a.attributes('href'))).toEqual(['/pages/circle-home'])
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
    await wrapper.findAll('button').find(b => b.text() === 'New Page')!.trigger('click')
    await flushPromises()

    const dialog = document.querySelector('[role="dialog"]')!
    expect(dialog.querySelector('h2')?.textContent).toBe('New Page')
    const labels = Array.from(dialog.querySelectorAll('label'))
    expect(labels.map(label => label.textContent)).toEqual(['Title', 'URL Path', 'Template'])
    const prefix = Array.from(dialog.querySelectorAll('span')).find(span => span.textContent === '/')
    expect(prefix, 'path prefix').toBeDefined()
    for (const el of [...labels, prefix!]) {
      expect(Array.from(el.classList), `<${el.tagName.toLowerCase()}> ${el.textContent}`).toContain('text-admin-muted')
    }

    const white = Array.from(dialog.querySelectorAll('*'))
      .filter(el => Array.from(el.classList).some(c => /(^|:)text-white/.test(c)))
    expect(white.map(el => el.outerHTML)).toEqual([])
  })
})
