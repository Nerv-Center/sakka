// Happy DOM 21 gives an iframe no window unless iframe page loading is on.
// @vitest-environment-options {"settings":{"enableIframePageLoading":true}}
import { afterEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import SectionPageEditor from './SectionPageEditor.vue'
import { listAllPosts } from '@/api/client'

const api = vi.hoisted(() => ({ getPageEditor: vi.fn(), getPageEditorCatalog: vi.fn(), savePageDraft: vi.fn(), publishPageDraft: vi.fn(), previewPageDraft: vi.fn(), getPublication: vi.fn() }))
const sidebarApi = vi.hoisted(() => ({ getSidebar: vi.fn(), saveSidebar: vi.fn(), publishSidebar: vi.fn(), previewSidebar: vi.fn(), listSidebarTargets: vi.fn() }))
const navigation = vi.hoisted(() => ({ leave: undefined as undefined | (() => boolean), update: undefined as undefined | (() => boolean) }))
vi.mock('vue-router', () => ({ onBeforeRouteLeave: (guard: () => boolean) => { navigation.leave = guard }, onBeforeRouteUpdate: (guard: () => boolean) => { navigation.update = guard } }))
vi.mock('@/api/page-editor', () => api)
vi.mock('@/api/sidebars', () => sidebarApi)
vi.mock('@/api/client', () => ({ listAllPosts: vi.fn().mockResolvedValue([]), listSpaces: vi.fn().mockResolvedValue([]), getSettings: vi.fn().mockResolvedValue({ config: { default_theme: 'vanilla-base' } }) }))
const initial = () => ({ slug: 'release', revision: 1, published_revision: null, draft: {
  title: 'Release', in_nav: false, nav_order: 0, document: { version: 1, theme: null, space: null, css: '', css_enabled: true, script: null, script_enabled: true,
    sections: [{ id: 'hero-1', name: 'Hero', type: 'hero', title: 'First', subtitle: '', cta_text: '', cta_url: '', hero_image: '', hero_style: 'split', css: '', css_enabled: true, script: null, script_enabled: true }] },
} })
async function render(sidebar = false, withoutSections = false) {
  const first = initial()
  if (withoutSections) first.draft.document.sections = []
  api.getPageEditor.mockResolvedValue(first)
  api.getPageEditorCatalog.mockResolvedValue({ types: [{ name: 'hero', label: 'Hero', fields: [{ name: 'title', label: 'Heading', field_type: 'text', default: '' }] }],
    themes: [{ slug: 'vanilla-base', name: 'Vanilla' }], spaces: [], allow_custom_js: true,
    snippets: [{ id: 'script-1', name: 'Interaction', type: 'js', code: 'root.addEventListener("click", () => {})', enabled: true, placement: 'pages', sort_order: 0 }] })
  api.previewPageDraft.mockResolvedValue({ token: 'test-token' })
  const base = initial()
  sidebarApi.getSidebar.mockResolvedValue({ ...base, draft: { title: 'Sidebar', document: { ...base.draft.document, theme: 'vanilla-base' }, targets: [{ kind: 'page', slug: 'news' }] } })
  sidebarApi.listSidebarTargets.mockResolvedValue([{ target: { kind: 'page', slug: 'news' }, name: 'News', theme: 'vanilla-base' }])
  sidebarApi.previewSidebar.mockResolvedValue({ token: 'sidebar-preview' })
  const wrapper = mount(SectionPageEditor, { props: { slug: 'release', sidebar }, global: {
    plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
    stubs: { RouterLink: { template: '<a><slot /></a>' }, SectionFields: true, BaseModal: { template: '<div><slot /></div>' } },
  } })
  await flushPromises()
  return wrapper
}
function button(wrapper: Awaited<ReturnType<typeof render>>, text: string) { return wrapper.findAll('button').find(b => b.text() === text)! }
afterEach(() => { vi.clearAllMocks(); vi.useRealTimers() })

describe('section composer', () => {
  it('opens another preview page at the top', async () => {
    // Set up the API mocks, then mount with a second assigned page to switch to.
    const wrapper = await render(true)
    const base = initial()
    sidebarApi.listSidebarTargets.mockResolvedValue([
      { target: { kind: 'page', slug: 'news' }, name: 'News', theme: 'vanilla-base' },
      { target: { kind: 'page', slug: 'about' }, name: 'About', theme: 'vanilla-base' },
    ])
    wrapper.unmount()
    sidebarApi.getSidebar.mockResolvedValue({ ...base, draft: { title: 'Sidebar', document: { ...base.draft.document, theme: 'vanilla-base' }, targets: [{ kind: 'page', slug: 'news' }, { kind: 'page', slug: 'about' }] } })
    const editor = mount(SectionPageEditor, { props: { slug: 'release', sidebar: true }, global: {
      plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
      stubs: { RouterLink: { template: '<a><slot /></a>' }, SectionFields: true, BaseModal: { template: '<div><slot /></div>' } },
    }, attachTo: document.body })
    await flushPromises()
    await editor.get('button[aria-label="Refresh preview"]').trigger('click')
    await flushPromises()

    const frame = () => editor.get('iframe').element as HTMLIFrameElement
    const preview = frame().contentWindow!
    window.dispatchEvent(new MessageEvent('message', { data: { type: 'sakka:preview-scroll', y: 400 }, source: preview }))
    await editor.get('.route-picker select').setValue('page:about')
    await flushPromises()
    const sent: unknown[] = []
    const next = frame().contentWindow!
    next.postMessage = ((message: unknown) => { sent.push(message) }) as typeof next.postMessage
    frame().dispatchEvent(new Event('load'))

    expect(sent).toContainEqual({ type: 'sakka:restore-scroll', y: 0 })
    editor.unmount()
  })

  it('edits shared scope and previews the assigned page through the sidebar API', async () => {
    const wrapper = await render(true)
    expect(wrapper.get('.used-on').text()).toContain('News')
    expect(wrapper.findAll('label').some(l => l.text().includes('Show on'))).toBe(true)
    await button(wrapper, 'Edit').trigger('click')
    expect(wrapper.find('fieldset.assignments').exists()).toBe(true)
    expect(wrapper.find('input[readonly]').exists()).toBe(false)
    await wrapper.find('fieldset.assignments input').setValue(false)
    expect(wrapper.get('.used-on').text()).toContain('Not assigned')
    await wrapper.find('fieldset.assignments input').setValue(true)
    await wrapper.get('button[aria-label="Refresh preview"]').trigger('click')
    await flushPromises()
    expect(sidebarApi.previewSidebar).toHaveBeenCalledWith('release', expect.objectContaining({ targets: [{ kind: 'page', slug: 'news' }] }), { kind: 'page', slug: 'news' }, false)
    expect(api.previewPageDraft).not.toHaveBeenCalled()
    wrapper.unmount()
  })
  it('keeps mobile controls/preview switches separate from theme settings', async () => {
    const wrapper = await render()
    expect(wrapper.attributes('data-pane')).toBe('controls')
    await button(wrapper, 'Preview').trigger('click')
    expect(wrapper.attributes('data-pane')).toBe('preview')
    await button(wrapper, 'Controls').trigger('click')
    expect(wrapper.attributes('data-pane')).toBe('controls')
    wrapper.unmount()
  })

  it('replaces controls with Advanced and writes CSS to the selected stable target', async () => {
    const wrapper = await render()
    wrapper.get('.inspector').element.scrollTop = 120
    await button(wrapper, 'Advanced').trigger('click')
    expect(wrapper.get('.inspector').element.scrollTop).toBe(0)
    expect(wrapper.find('.section-outline').exists()).toBe(false)
    await wrapper.find('textarea').setValue('& { color: red; }')
    await button(wrapper, 'Apply to preview').trigger('click'); await flushPromises()
    expect(api.previewPageDraft).toHaveBeenLastCalledWith('release', expect.objectContaining({ document: expect.objectContaining({ css: '', sections: [expect.objectContaining({ id: 'hero-1', css: '& { color: red; }' })] }) }), false)
    await wrapper.find('select').setValue('page')
    await wrapper.find('textarea').setValue('& { padding: 12px; }')
    await button(wrapper, 'Apply to preview').trigger('click'); await flushPromises()
    expect(api.previewPageDraft).toHaveBeenLastCalledWith('release', expect.objectContaining({ document: expect.objectContaining({ css: '& { padding: 12px; }' }) }), false)
    await button(wrapper, 'Back to controls').trigger('click')
    expect(wrapper.find('.section-outline').exists()).toBe(true)
    wrapper.unmount()
  })

  it('blocks leaving with unsaved changes and shows a save action in the error', async () => {
    const wrapper = await render()
    expect(navigation.leave?.()).toBe(true)
    await wrapper.get('input').setValue('Renamed section')
    expect(navigation.leave?.()).toBe(false)
    expect(navigation.update?.()).toBe(false)
    await flushPromises()
    expect(wrapper.text()).toContain('Save your changes before leaving.')
    await button(wrapper, 'Dismiss').trigger('click')
    expect(wrapper.text()).not.toContain('Save your changes before leaving.')
    const event = new Event('beforeunload', { cancelable: true })
    window.dispatchEvent(event)
    expect(event.defaultPrevented).toBe(true)
    wrapper.unmount()
  })

  it('explicit interaction testing opts in and the iframe has an opaque sandbox', async () => {
    const wrapper = await render()
    await button(wrapper, 'Advanced').trigger('click')
    await button(wrapper, 'JavaScript').trigger('click')
    await wrapper.findAll('select')[1]!.setValue('script-1')
    await button(wrapper, 'Test interaction').trigger('click'); await flushPromises()
    expect(api.previewPageDraft).toHaveBeenLastCalledWith('release', expect.any(Object), true)
    expect(wrapper.find('iframe').attributes('sandbox')).toBe('allow-scripts')
    expect(wrapper.attributes('data-pane')).toBe('preview')
    await button(wrapper, 'Stop testing').trigger('click'); await flushPromises()
    expect(api.previewPageDraft).toHaveBeenLastCalledWith('release', expect.any(Object), false)
    wrapper.unmount()
  })
})

it('shows the shared empty state with an Add section button for a page without sections', async () => {
  const wrapper = await render(false, true)
  try {
    expect(wrapper.text()).toContain('No sections.')
    expect(wrapper.text()).not.toContain('Start your page')
    const add = wrapper.get('.section-settings button.btn-secondary')
    expect(add.text()).toBe('Add section')
    expect(add.attributes('disabled')).toBeUndefined()
    await add.trigger('click')
    expect(wrapper.find('.type-picker').exists()).toBe(true)
  } finally { wrapper.unmount() }
})

it('keeps section controls available when only the post inventory fails', async () => {
  vi.mocked(listAllPosts).mockRejectedValueOnce(new Error('Posts unavailable'))
  const wrapper = await render()
  try {
    expect(wrapper.text()).toContain('Posts unavailable')
    expect(wrapper.get('.inspector-head button').attributes('disabled')).toBeUndefined()
  } finally { wrapper.unmount() }
})
