import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { mount, flushPromises, enableAutoUnmount } from '@vue/test-utils'
import SpaceMembersSection from './SpaceMembersSection.vue'
import { listSpaceMembers, inviteSpaceMember, deleteSpacePermission } from '@/api/client'

vi.mock('@/api/client', () => ({
  listSpaceMembers: vi.fn(),
  inviteSpaceMember: vi.fn(),
  deleteSpacePermission: vi.fn(),
}))

enableAutoUnmount(afterEach)

const mountOpts = {
  props: { space: 'tech' },
  global: { stubs: { SectionCard: { template: '<div><slot /></div>' } } },
}

beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(listSpaceMembers).mockResolvedValue([])
})

describe('SpaceMembersSection', () => {
  it('loads members on mount', async () => {
    vi.mocked(listSpaceMembers).mockResolvedValue([{ user_id: 2, username: 'bob', role: 'editor' }])
    const w = mount(SpaceMembersSection, mountOpts)
    await flushPromises()
    expect(listSpaceMembers).toHaveBeenCalledWith('tech')
    const list = w.find('[data-testid="member-list"]').text()
    expect(list).toContain('bob')
    expect(list).toContain('editor')
  })

  it('invites by username + role and reflects the updated list', async () => {
    vi.mocked(inviteSpaceMember).mockResolvedValue([{ user_id: 3, username: 'carol', role: 'reader' }])
    const w = mount(SpaceMembersSection, mountOpts)
    await flushPromises()
    await w.find('[data-testid="invite-username"]').setValue('carol')
    await w.find('[data-testid="invite-role"]').setValue('reader')
    await w.find('[data-testid="invite-username"]').trigger('keydown.enter')
    await flushPromises()
    expect(inviteSpaceMember).toHaveBeenCalledWith('tech', 'carol', 'reader')
    expect(w.find('[data-testid="member-list"]').text()).toContain('carol')
  })

  it('removes a member by user_id', async () => {
    vi.mocked(listSpaceMembers).mockResolvedValue([{ user_id: 3, username: 'carol', role: 'reader' }])
    vi.mocked(deleteSpacePermission).mockResolvedValue({ deleted: true })
    const w = mount(SpaceMembersSection, mountOpts)
    await flushPromises()
    await w.find('[data-testid="member-list"] button').trigger('click')
    await flushPromises()
    expect(deleteSpacePermission).toHaveBeenCalledWith('tech', 3)
    expect(w.find('[data-testid="member-list"]').exists()).toBe(false)
  })

  it('refetches when the space prop changes (no stale members on space switch)', async () => {
    const w = mount(SpaceMembersSection, mountOpts)
    await flushPromises()
    expect(listSpaceMembers).toHaveBeenCalledWith('tech')

    await w.setProps({ space: 'art' })
    await flushPromises()
    expect(listSpaceMembers).toHaveBeenCalledWith('art')
    expect(listSpaceMembers).toHaveBeenCalledTimes(2)
  })
})
