import { describe, expect, it, vi } from 'vitest'
import { config, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { createMemoryHistory, createRouter } from 'vue-router'
import en from '@/i18n/locales/en.json'
import MediaPage from './MediaPage.vue'

vi.mock('@/api/client', () => ({
  listSpaces: vi.fn().mockResolvedValue([]),
  getEncodingCatalog: vi.fn(), createEncodingPreset: vi.fn(), submitEncodingJobs: vi.fn(),
}))
vi.mock('@/api/post-lists', () => ({ listEveryReadablePost: vi.fn().mockResolvedValue([]), listEverySpacePost: vi.fn().mockResolvedValue([]) }))
vi.mock('@/api/media', () => ({
  listAdminMedia: vi.fn().mockResolvedValue([]),
  getMediaConfig: vi.fn().mockResolvedValue({
    backends: [
      { name: 'local', type: 'local', path_style: false, upload_available: true },
      { name: 'media-s3', type: 's3', path_style: false, upload_available: true },
    ],
    default_backend: 'local', selected_upload_backend: 'local', upload_default: 'local', private_upload_default: 'local', private_upload_default_with_s3: 'local', s3_available: true,
  }),
  getUploadUsage: vi.fn().mockResolvedValue(null),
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

describe('MediaPage backend filter', () => {
  // A selected backend draws like the selected All button; the dot keeps the colour of its type.
  it.each(['local', 'media-s3'])('draws the selected %s button in the accent tint, text and border', async name => {
    const wrapper = await render()
    const button = wrapper.findAll('button').find(b => b.text().startsWith(name))!
    await button.trigger('click')
    expect(button.classes()).toEqual(expect.arrayContaining(['bg-admin-accent-soft', 'text-admin-accent-text', 'border-admin-accent']))
    expect(button.classes().filter(c => /amber|green/.test(c))).toEqual([])
    wrapper.unmount()
  })

  it('keeps the active list filter independent of the upload destination', async () => {
    const wrapper = await render()
    const filter = wrapper.findAll('button').find(b => b.text().startsWith('media-s3'))!
    await filter.trigger('click')
    await wrapper.findAll('button').find(b => b.text() === 'Upload')!.trigger('click')
    const picker = wrapper.get<HTMLSelectElement>('select.input-base')
    expect(picker.element.value).toBe('local')
    await picker.setValue('media-s3')
    const all = wrapper.findAll('button').find(b => b.text() === 'All' && b.element.parentElement?.contains(filter.element))!
    await all.trigger('click')
    expect(all.classes()).toContain('bg-admin-accent-soft')
    expect(picker.element.value).toBe('media-s3')
    wrapper.unmount()
  })
})
