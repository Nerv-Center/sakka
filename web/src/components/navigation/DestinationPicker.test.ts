import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import DestinationPicker from './DestinationPicker.vue'
import { searchDestinations } from '@/api/space-navigation'
vi.mock('@/api/space-navigation', () => ({ searchDestinations: vi.fn() }))
beforeEach(() => { vi.useFakeTimers(); vi.mocked(searchDestinations).mockResolvedValue({ items: [{ title: 'Characters', target: { kind: 'page', scope: { kind: 'this_space' }, key: 'page-key' }, published: false, public_url: null }], next_cursor: null }) })
afterEach(() => { vi.useRealTimers(); vi.clearAllMocks() })
const render = () => mount(DestinationPicker, { props: { space: 'news' }, global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { Teleport: true } } })
it('labels the return to spaces after selecting another space without translation warnings', async () => {
  vi.mocked(searchDestinations).mockResolvedValue({ items: [{ title: 'Other space', target: { kind: 'portal', scope: { kind: 'space', key: 'other' } }, published: true, public_url: '/blogs/other/' }], next_cursor: null })
  const warn = vi.spyOn(console, 'warn').mockImplementation(() => {})
  const wrapper = render()
  try {
    await wrapper.findAll('button').find(button => button.text() === 'Another space')!.trigger('click')
    await vi.advanceTimersByTimeAsync(160); await flushPromises()
    await wrapper.get('[data-destination="0"]').trigger('click')
    expect(wrapper.get('.other-space button').text()).toBe('Spaces')
    expect(warn.mock.calls.filter(([message]) => String(message).includes('[intlify]'))).toEqual([])
  } finally { wrapper.unmount(); warn.mockRestore() }
})
it('selects a typed draft destination without converting it to a URL', async () => {
  const wrapper = render()
  try {
    await vi.advanceTimersByTimeAsync(160); await flushPromises()
    expect(searchDestinations).toHaveBeenCalledWith('news', expect.objectContaining({ limit: 25 }), expect.any(AbortSignal))
    await wrapper.get('[data-destination="0"]').trigger('click')
    await wrapper.findAll('button').find(button => button.text() === 'Use destination')!.trigger('click')
    expect(wrapper.emitted('select')?.[0]?.[0]).toEqual({ target: { kind: 'page', scope: { kind: 'this_space' }, key: 'page-key' } })
    expect(wrapper.text()).toContain('Draft')
  } finally { wrapper.unmount() }
})
it('prevents unsafe URL selection and permits an explicit external destination', async () => {
  const wrapper = render()
  try {
    await wrapper.findAll('button').find(button => button.text() === 'URL')!.trigger('click')
    const apply = wrapper.findAll('button').find(button => button.text() === 'Use destination')!
    for (const url of ['javascript:alert(1)', 'https://example.com/\u0000bad', 'https://example.com/\u007fbad', 'https://example.com/ bad', 'https://example.com/\\bad', 'https://user:password@example.com/']) {
      await wrapper.get('input[inputmode=url]').setValue(url)
      expect(apply.attributes('disabled'), url).toBeDefined()
    }
    await wrapper.get('input[inputmode=url]').setValue('https://example.com/game')
    expect(wrapper.findAll('button').find(button => button.text() === 'Use destination')!.attributes('disabled'), wrapper.html()).toBeUndefined()
    await wrapper.findAll('button').find(button => button.text() === 'Use destination')!.trigger('click')
    expect(wrapper.emitted('select')?.[0]?.[0]).toEqual({ target: { kind: 'url', url: 'https://example.com/game' } })
  } finally { wrapper.unmount() }
})
