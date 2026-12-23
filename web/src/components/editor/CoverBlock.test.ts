import { afterEach, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { uploadMedia } from '@/api/media'
import { useEditorState } from '@/composables/useEditorState'
import CoverBlock from './CoverBlock.vue'

vi.mock('@/api/media', () => ({
  getUploadUsage: vi.fn().mockResolvedValue(null), listMedia: vi.fn().mockResolvedValue([]), uploadMedia: vi.fn(),
}))
vi.mock('@/api/media-metadata', () => ({ getMediaMetadata: vi.fn().mockResolvedValue({ can_edit: true }) }))

const { init, cover } = useEditorState()
afterEach(() => { init({}); vi.clearAllMocks() })

it.each([
  ['vault', 'vault'],
  [undefined, undefined],
])('stores an uploaded cover in the space of the post (%s)', async (space, target) => {
  init({ space })
  const url = '/media/vault/cover.png'
  vi.mocked(uploadMedia).mockResolvedValueOnce([{ name: 'vault/cover.png', url, size: 1 }])
  const wrapper = mount(CoverBlock, {
    props: { zone: 'panel' },
    global: {
      plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
      stubs: { BaseModal: { template: '<div><slot /></div>' } },
    },
  })
  try {
    await wrapper.findAll('button').find(button => button.text() === 'Choose from media')!.trigger('click')
    await flushPromises()
    const input = wrapper.get('input[type="file"]')
    Object.defineProperty(input.element, 'files', { value: [new File(['x'], 'cover.png', { type: 'image/png' })] })
    await input.trigger('change')
    await flushPromises()
    expect(uploadMedia).toHaveBeenCalledExactlyOnceWith(expect.anything(), target)
    expect(cover.value).toBe(url)
  } finally { wrapper.unmount() }
})
