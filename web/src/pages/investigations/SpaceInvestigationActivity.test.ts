import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { listSpaceInvestigations } from '@/api/investigations'
import SpaceInvestigationActivity from './SpaceInvestigationActivity.vue'
vi.mock('@/api/investigations', () => ({ listSpaceInvestigations: vi.fn() }))
enableAutoUnmount(afterEach)
afterEach(() => vi.clearAllMocks())
const plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } })]
describe('space activity', () => {
  it('loads only the selected space and expands a long recorded reason', async () => {
    const reason = 'Report 817: ' + 'Long recorded reason. '.repeat(20)
    vi.mocked(listSpaceInvestigations).mockResolvedValue({ server_now: 4000, grants: [{ id: 'ended-1', actor_name: 'former-investigator', actor_user_id: null, canonical_reference: '/blogs/archive/reports/817/', reference: { kind: 'post', space: 'archive', category: 'reports', slug: '817' }, created_at: 100, expires_at: 3700, ended_at: 200, server_now: 4000, status: 'revoked', reason, views: 2 }] })
    const wrapper = mount(SpaceInvestigationActivity, { props: { space: 'archive' }, global: { plugins } })
    await flushPromises()
    expect(listSpaceInvestigations).toHaveBeenCalledWith('archive', { limit: 10, offset: 0 }, expect.any(AbortSignal))
    expect(wrapper.text()).toContain('former-investigator')
    expect(wrapper.findAll('h1').map(heading => heading.text())).toEqual(['Activity'])
    expect(wrapper.findAll('h2')).toHaveLength(0)
    expect(wrapper.text()).not.toContain('Every view is recorded.')
    expect(wrapper.get('details').text()).toContain(reason.trim())
    expect(wrapper.findAll('button').some(b => b.text() === 'Open item')).toBe(false)
  })
  it('shows a retryable failure without inventing an empty activity list', async () => {
    vi.mocked(listSpaceInvestigations).mockRejectedValue(new Error('offline'))
    const wrapper = mount(SpaceInvestigationActivity, { props: { space: 'archive' }, global: { plugins } })
    await flushPromises()
    expect(wrapper.get('[role="alert"]').text()).toBe('Could not load investigation activity.')
    expect(wrapper.text()).not.toContain('No ended investigations.')
  })
})
