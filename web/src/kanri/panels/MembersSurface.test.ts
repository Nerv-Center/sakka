import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { mount, flushPromises, enableAutoUnmount, config } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]
import MembersSurface from './MembersSurface.vue'
import type { SpaceInfo } from '@/api/types'
import {
  listSpaceMembers, inviteSpaceMember, setSpacePermission, deleteSpacePermission,
} from '@/api/client'

// Mock the whole client so no real network happens. UsersPage (the scope=null
// delegate) is stubbed at mount time, so its own imports never run here.
vi.mock('@/api/client', () => ({
  listSpaceMembers: vi.fn(),
  inviteSpaceMember: vi.fn(),
  setSpacePermission: vi.fn(),
  deleteSpacePermission: vi.fn(),
}))

enableAutoUnmount(afterEach)

function makeSpace(slug = 'tech'): SpaceInfo {
  return {
    slug, name: 'Tech', description: null, theme: null, space_type: 'blog',
    category_count: 0,
    layout: null, cover: null, cover_remix_id: null,
    visibility: 'public', default_visibility: null, default_license: null,
    backend_name: null, git_remote: null,
  }
}

// Stub UsersPage so the scope=null branch renders a recognizable marker
// without pulling UsersPage's i18n/usePageLoad machinery into the test.
const usersStub = { template: '<div data-testid="users-stub">USERS</div>' }

function mountSpace() {
  return mount(MembersSurface, {
    props: { scope: makeSpace() },
    global: { stubs: { UsersPage: usersStub } },
  })
}

beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(listSpaceMembers).mockResolvedValue([])
})

describe('MembersSurface — space scope', () => {
  it('loads the space roster on mount and lists members', async () => {
    vi.mocked(listSpaceMembers).mockResolvedValue([
      { user_id: 2, username: 'bob', role: 'author' },
      { user_id: 3, username: 'carol', role: 'editor' },
    ])
    const w = mountSpace()
    await flushPromises()
    expect(listSpaceMembers).toHaveBeenCalledWith('tech')
    const text = w.find('[data-testid="members-roster"]').text()
    expect(text).toContain('bob')
    expect(text).toContain('carol')
  })

  it('names roles in the badge and the select, and keeps the role value on the select', async () => {
    vi.mocked(listSpaceMembers).mockResolvedValue([
      { user_id: 2, username: 'bob', role: 'space-admin' },
    ])
    const w = mountSpace()
    await flushPromises()
    const roster = w.find('[data-testid="members-roster"]')
    expect(roster.text()).toContain('Space admin')
    expect(roster.text()).not.toContain('space-admin')
    const select = w.find('[data-testid="role-select-2"]')
    expect(select.element).toHaveProperty('value', 'space-admin')
    expect(select.findAll('option').map(o => o.text())).toEqual(['Reader', 'Author', 'Editor', 'Space admin'])
    expect(w.find('[data-testid="invite-role"]').findAll('option').map(o => o.text())).toEqual(['Reader', 'Author', 'Editor', 'Space admin'])
  })

  it('labels the surface "Members" in a space', async () => {
    const w = mountSpace()
    await flushPromises()
    expect(w.find('[data-testid="members-title"]').text()).toContain('Members')
  })

  it('inline role change calls setSpacePermission and updates the row', async () => {
    vi.mocked(listSpaceMembers).mockResolvedValue([
      { user_id: 2, username: 'bob', role: 'author' },
    ])
    vi.mocked(setSpacePermission).mockResolvedValue({ user_id: 2, space_slug: 'tech', role: 'editor' })
    const w = mountSpace()
    await flushPromises()
    const select = w.find('[data-testid="role-select-2"]')
    await select.setValue('editor')
    await flushPromises()
    expect(setSpacePermission).toHaveBeenCalledWith('tech', 2, 'editor')
    // Row reflects the new role.
    expect(w.find('[data-testid="role-select-2"]').element).toHaveProperty('value', 'editor')
  })

  it('does not call setSpacePermission when the role is unchanged', async () => {
    vi.mocked(listSpaceMembers).mockResolvedValue([
      { user_id: 2, username: 'bob', role: 'author' },
    ])
    const w = mountSpace()
    await flushPromises()
    const select = w.find('[data-testid="role-select-2"]')
    await select.setValue('author') // same as current
    await flushPromises()
    expect(setSpacePermission).not.toHaveBeenCalled()
  })

  it('remove calls deleteSpacePermission and drops the row', async () => {
    vi.mocked(listSpaceMembers).mockResolvedValue([
      { user_id: 2, username: 'bob', role: 'author' },
    ])
    vi.mocked(deleteSpacePermission).mockResolvedValue({ deleted: true })
    const w = mountSpace()
    await flushPromises()
    await w.find('[data-testid="remove-2"]').trigger('click')
    await flushPromises()
    expect(deleteSpacePermission).toHaveBeenCalledWith('tech', 2)
    expect(w.find('[data-testid="role-select-2"]').exists()).toBe(false)
  })

  it('invite calls inviteSpaceMember with the typed username + role and refreshes the list', async () => {
    vi.mocked(inviteSpaceMember).mockResolvedValue([
      { user_id: 9, username: 'newbie', role: 'author' },
    ])
    const w = mountSpace()
    await flushPromises()
    await w.find('[data-testid="invite-username"]').setValue('newbie')
    await w.find('[data-testid="invite-role"]').setValue('author')
    await w.find('[data-testid="invite-add"]').trigger('click')
    await flushPromises()
    expect(inviteSpaceMember).toHaveBeenCalledWith('tech', 'newbie', 'author')
    expect(w.find('[data-testid="members-roster"]').text()).toContain('newbie')
  })

  it('surfaces a load error', async () => {
    vi.mocked(listSpaceMembers).mockRejectedValue(new Error('boom'))
    const w = mountSpace()
    await flushPromises()
    expect(w.find('[data-testid="members-error"]').text()).toContain('boom')
  })
})

describe('MembersSurface — instance scope', () => {
  it('delegates to UsersPage when scope is null (no space roster fetch)', async () => {
    const w = mount(MembersSurface, {
      props: { scope: null },
      global: { stubs: { UsersPage: usersStub } },
    })
    await flushPromises()
    expect(w.find('[data-testid="users-stub"]').exists()).toBe(true)
    // The space roster must not render or fetch in instance scope.
    expect(w.find('[data-testid="members-roster"]').exists()).toBe(false)
    expect(listSpaceMembers).not.toHaveBeenCalled()
  })
})
