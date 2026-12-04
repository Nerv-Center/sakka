import { beforeEach, describe, expect, it, vi } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import SpacePermissionsSettings from './SpacePermissionsSettings.vue'
import { listAdminSpaces, listSpaces } from '@/api/client'

vi.mock('@/api/client', () => ({
  listAdminSpaces: vi.fn().mockResolvedValue([
    { slug: 'public-space', name: 'Public space' },
    { slug: 'private-space', name: 'Private space' },
  ]),
  listSpaces: vi.fn().mockResolvedValue([{ slug: 'public-space', name: 'Public space' }]),
}))

beforeEach(() => vi.clearAllMocks())

describe('instance space policy targets', () => {
  it('uses the admin inventory so private spaces without membership can be selected', async () => {
    const wrapper = mount(SpacePermissionsSettings, { global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { SpacePermissionPolicy: true } } })
    await flushPromises()
    expect(listAdminSpaces).toHaveBeenCalledOnce()
    expect(listSpaces).not.toHaveBeenCalled()
    await wrapper.get('.select-trigger').trigger('click')
    const privateOption = wrapper.findAll('.cursor-pointer').find(option => option.text() === 'Private space')
    expect(privateOption).toBeDefined()
    await privateOption!.trigger('click')
    expect(wrapper.get('space-permission-policy-stub').attributes('space')).toBe('private-space')
  })
})

it('labels the space picker', async () => {
  const w = mount(SpacePermissionsSettings, { global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { SpacePermissionPolicy: true } } })
  await flushPromises()
  expect(w.get('label').text()).toBe('Space')
  expect(w.get('[data-testid=space-picker-card]').text()).toContain('Space')
  expect(w.get('.select-trigger').attributes('aria-label')).toBe('Space')
})

it('says there are no spaces when none exist', async () => {
  vi.mocked(listAdminSpaces).mockResolvedValueOnce([])
  const w = mount(SpacePermissionsSettings, { global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { SpacePermissionPolicy: true } } })
  await flushPromises()
  expect(w.text()).toBe('No spaces yet.')
})
