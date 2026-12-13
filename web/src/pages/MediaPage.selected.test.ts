import { describe, expect, it, vi } from 'vitest'
import { config, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { createMemoryHistory, createRouter } from 'vue-router'
import en from '@/i18n/locales/en.json'
import type { AdminMediaEntry } from '@/api/types'
import MediaPage from './MediaPage.vue'

// Eight spaces make nine tabs with All, past the eight that fit as tabs, so the space list is a dropdown.
const SPACES = ['archive', 'brand', 'campaigns', 'docs', 'events', 'guides', 'help', 'press']
const entry = (filename: string): AdminMediaEntry => ({
  filename, content_type: 'image/png', size: 1024, sha256: filename, uploaded_at: 1_794_500_000,
  url: `/media/${filename}`, backend: 'local', backend_kind: 'local', is_private: false,
})

vi.mock('@/api/client', () => ({
  listSpaces: vi.fn().mockResolvedValue([]),
  getEncodingCatalog: vi.fn(), createEncodingPreset: vi.fn(), submitEncodingJobs: vi.fn(),
}))
vi.mock('@/api/post-lists', () => ({ listEveryReadablePost: vi.fn().mockResolvedValue([]), listEverySpacePost: vi.fn().mockResolvedValue([]) }))
vi.mock('@/api/media', () => ({
  listAdminMedia: vi.fn(async () => SPACES.map(space => entry(`${space}/photo.png`))),
  getMediaConfig: vi.fn().mockResolvedValue({ backends: [{ name: 'local', type: 'local', path_style: false }], default_backend: 'local', s3_available: false }),
  getMediaUsage: vi.fn().mockResolvedValue([]), uploadMedia: vi.fn(), deleteMedia: vi.fn(), bulkDeleteMedia: vi.fn(), downloadMediaZip: vi.fn(), bulkMoveMedia: vi.fn(), setMediaVisibility: vi.fn(),
}))

async function render() {
  const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/admin/media', component: MediaPage }] })
  await router.push('/admin/media')
  await router.isReady()
  config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } }), router]
  config.global.stubs = { teleport: true }
  const wrapper = mount(MediaPage)
  await flushPromises()
  return wrapper
}

const fills = (classes: string[]) => classes.filter(c => /^bg-/.test(c))

describe('MediaPage space list', () => {
  // UnoCSS emits bg-transparent after bg-admin-accent-soft, so a static bg-transparent on the row hides the active
  // space's tint.
  it('gives the active space one fill utility, and the other spaces another', async () => {
    const wrapper = await render()
    const open = async () => wrapper.findAll('button').find(b => b.find('.i-carbon-chevron-down').exists())!.trigger('click')
    await open()
    await wrapper.findAll('.max-h-60 button').find(b => b.text().startsWith('docs'))!.trigger('click')
    await open()
    const rows = wrapper.findAll('.max-h-60 button')
    expect(fills(rows.find(b => b.text().startsWith('docs'))!.classes())).toEqual(['bg-admin-accent-soft'])
    expect(fills(rows.find(b => b.text().startsWith('events'))!.classes())).toEqual(['bg-transparent'])
    wrapper.unmount()
  })
})

describe('MediaPage media cards', () => {
  // UnoCSS emits bg-admin-surface after bg-admin-accent-soft, so a static bg-admin-surface on the card hides the
  // selected card's tint, both for the card open in the detail panel and for cards picked with Ctrl+Click.
  it('gives a selected card, a Ctrl+Click selected card and an unselected card one fill utility each', async () => {
    const wrapper = await render()
    const card = (n: number) => wrapper.findAll('.media-card')[n]!
    await card(0).trigger('click')
    expect(fills(card(0).classes())).toEqual(['bg-admin-accent-soft'])
    expect(fills(card(2).classes())).toEqual(['bg-admin-surface'])
    await card(1).trigger('click', { ctrlKey: true })
    expect(fills(card(1).classes())).toEqual(['bg-admin-accent-soft'])
    expect(fills(card(2).classes())).toEqual(['bg-admin-surface'])
    wrapper.unmount()
  })
})
