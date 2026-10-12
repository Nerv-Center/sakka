import { beforeEach, describe, expect, it, vi } from 'vitest'
import { config, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'

vi.mock('@/api/client', () => ({ verifyCanary: vi.fn() }))

import CanaryVerification from './CanaryVerification.vue'
import { verifyCanary } from '@/api/client'

const messages = {
  en: {
    ...en,
    settings: {
      ...en.settings,
      botProtectionSettings: {
        ...en.settings.botProtectionSettings,
        canary: {
          ...en.settings.botProtectionSettings.canary,
          title: 'Canary token verification',
          subtitle: 'Detect if your content was scraped',
          hint: 'Paste copied content to check for this site’s marker.',
          embeddingActive: 'New builds are embedding canary markers.',
          embeddingOff: 'Embedding is off. Verification still works for previously marked text.',
          embeddingUnknown: 'Embedding status is unavailable. Verification still works.',
          textLabel: 'Text to check',
          placeholder: 'Paste copied HTML or text here…',
          pagePathLabel: 'Page path (optional)',
          pagePathPlaceholder: '/blog/my-post',
          checking: 'Checking…',
          verify: 'Verify',
          verifyError: 'Couldn’t verify the canary marker. Try again.',
          tokenFound: 'Canary token found',
          fingerprint: 'Fingerprint',
          verified: 'Verified — this content came from {path}',
          mismatch: 'Token found but does not match the specified page path.',
          providePathHint: 'Provide a page path to verify the exact source.',
          notFound: 'No canary token found',
          notFoundDesc: 'No marker from this site was found. This does not establish whether the text was copied.',
        },
      },
    },
  },
}

config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages })]

describe('CanaryVerification', () => {
  beforeEach(() => vi.clearAllMocks())

  async function mountOpen(embeddingActive: boolean | null = true) {
    const wrapper = mount(CanaryVerification, { props: { embeddingActive } })
    await wrapper.get('button').trigger('click')
    return wrapper
  }

  it('stays available but initially closed when embedding is off', async () => {
    const wrapper = mount(CanaryVerification, { props: { embeddingActive: false } })

    expect(wrapper.text()).toContain('Canary token verification')
    expect(wrapper.text()).not.toContain('Embedding is off')

    await wrapper.get('button').trigger('click')

    expect(wrapper.text()).toContain('Embedding is off. Verification still works for previously marked text.')
  })

  it('submits copied text with an optional trimmed path and renders the exact source result', async () => {
    vi.mocked(verifyCanary).mockResolvedValue({ found: true, verified: true, fingerprint: 'a1b2c3d4' })
    const wrapper = await mountOpen()
    expect(wrapper.text()).toContain('New builds are embedding canary markers.')

    await wrapper.get('textarea').setValue('copied text')
    await wrapper.get('input').setValue('  /blog/my-post  ')
    await wrapper.get('[data-action="verify-canary"]').trigger('click')
    await flushPromises()

    expect(verifyCanary).toHaveBeenCalledWith({ text: 'copied text', page_path: '/blog/my-post' })
    expect(wrapper.get('[role="status"]').text()).toContain('Canary token found')
    expect(wrapper.get('[role="status"]').text()).toContain('a1b2c3d4')
    expect(wrapper.get('[role="status"]').text()).toContain('Verified — this content came from /blog/my-post')
  })

  it('represents found, mismatch, and not-found as distinct results', async () => {
    vi.mocked(verifyCanary)
      .mockResolvedValueOnce({ found: true, verified: null, fingerprint: 'ffff0000' })
      .mockResolvedValueOnce({ found: true, verified: false, fingerprint: 'ffff0000' })
      .mockResolvedValueOnce({ found: false, verified: null, fingerprint: null })
    const wrapper = await mountOpen()
    const text = wrapper.get('textarea')
    const path = wrapper.get('input')
    const verify = wrapper.get('[data-action="verify-canary"]')

    await text.setValue('first sample')
    await verify.trigger('click')
    await flushPromises()
    expect(wrapper.get('[role="status"]').text()).toContain('Provide a page path')

    await path.setValue('/wrong-page')
    await verify.trigger('click')
    await flushPromises()
    expect(wrapper.get('[role="status"]').text()).toContain('does not match')

    await text.setValue('third sample')
    await verify.trigger('click')
    await flushPromises()
    expect(wrapper.get('[role="status"]').text()).toContain('No canary token found')
    expect(wrapper.get('[role="status"]').text()).toContain('does not establish whether the text was copied')
  })

  it('shows a distinct checking state and an inline request error', async () => {
    let reject!: (cause: unknown) => void
    vi.mocked(verifyCanary).mockReturnValue(new Promise<never>((_, rejectPromise) => { reject = rejectPromise }))
    const wrapper = await mountOpen(null)
    expect(wrapper.text()).toContain('Embedding status is unavailable. Verification still works.')
    await wrapper.get('textarea').setValue('copied text')

    await wrapper.get('[data-action="verify-canary"]').trigger('click')
    expect(wrapper.get('[data-action="verify-canary"]').attributes('disabled')).toBeDefined()
    expect(wrapper.get('[role="status"]').text()).toContain('Checking…')

    reject(new Error('Service unavailable'))
    await flushPromises()
    expect(wrapper.get('[role="alert"]').text()).toContain('Service unavailable')
    expect(wrapper.get('[data-action="verify-canary"]').attributes('disabled')).toBeUndefined()
  })

  it('invalidates results on edit and ignores superseded request completions', async () => {
    let resolveFirst!: (value: { found: boolean; verified: boolean | null; fingerprint: string | null }) => void
    vi.mocked(verifyCanary)
      .mockReturnValueOnce(new Promise(resolve => { resolveFirst = resolve }))
      .mockResolvedValueOnce({ found: false, verified: null, fingerprint: null })
    const wrapper = await mountOpen()
    const text = wrapper.get('textarea')

    await text.setValue('first sample')
    await wrapper.get('[data-action="verify-canary"]').trigger('click')
    await text.setValue('replacement sample')
    expect(wrapper.find('[role="status"]').exists()).toBe(false)
    expect(wrapper.get('[data-action="verify-canary"]').attributes('disabled')).toBeUndefined()

    await wrapper.get('[data-action="verify-canary"]').trigger('click')
    await flushPromises()
    expect(wrapper.get('[role="status"]').text()).toContain('No canary token found')

    resolveFirst({ found: true, verified: true, fingerprint: 'stale000' })
    await flushPromises()
    expect(wrapper.get('[role="status"]').text()).toContain('No canary token found')
    expect(wrapper.text()).not.toContain('stale000')

    await wrapper.get('input').setValue('/different-page')
    expect(wrapper.find('[role="status"]').exists()).toBe(false)
  })
})
