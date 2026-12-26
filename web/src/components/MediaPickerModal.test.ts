import { expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import MediaPickerModal from './MediaPickerModal.vue'

vi.mock('@/api/media', () => ({
  getUploadUsage: vi.fn().mockResolvedValue(null),
  listMedia: vi.fn().mockResolvedValue([{ name: 'vault/clip.mp4', url: 'https://s3.example/bucket/vault/clip.mp4?X-Amz-Expires=3600&X-Amz-Signature=abc', size: 1 }]),
  uploadMedia: vi.fn(),
}))
vi.mock('@/api/media-metadata', () => ({ getMediaMetadata: vi.fn().mockResolvedValue({ can_edit: true }) }))

it('picks a private video on S3 by the address to store', async () => {
  const wrapper = mount(MediaPickerModal, {
    props: { extensions: ['mp4', 'webm'] },
    global: {
      plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
      stubs: { BaseModal: { template: '<div><slot /></div>' } },
    },
  })
  try {
    await flushPromises()
    await wrapper.get('.aspect-square').trigger('click')
    await flushPromises()
    expect(wrapper.emitted('select')).toEqual([['/media/vault/clip.mp4', { alt: '', caption: '' }]])
  } finally { wrapper.unmount() }
})
