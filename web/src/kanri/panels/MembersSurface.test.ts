import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { mount, flushPromises, enableAutoUnmount, config, type VueWrapper } from '@vue/test-utils'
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

// The signed-in viewer is user 1.
type Viewer = { id: number; username: string; role: string }
const auth = vi.hoisted(() => ({
  ensureLoaded: vi.fn(async () => {}),
  user: undefined as unknown as import('vue').Ref<Viewer | null>,
}))
const VIEWER: Viewer = { id: 1, username: 'me', role: 'user' }
vi.mock('@/composables/useAuth', async () => {
  const { ref } = await import('vue')
  auth.user = ref<Viewer | null>({ id: 1, username: 'me', role: 'user' })
  return { useAuth: () => ({ user: auth.user, ensureLoaded: auth.ensureLoaded }) }
})

// happy-dom has no modal <dialog>; the dialog's own behaviour is mood-web's and tested there.
vi.mock('mood-web/vue', async importOriginal => {
  const { shallowRef } = await import('vue')
  return { ...await importOriginal<typeof import('mood-web/vue')>(), useDialog: () => ({ controller: shallowRef(null) }) }
})

enableAutoUnmount(afterEach)

const ME = { user_id: 1, username: 'me', role: 'space-admin' }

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
    global: { stubs: { UsersPage: usersStub, teleport: true } },
    attachTo: document.body,
  })
}

// The popover reports a show or hide one task later, as the browser does.
const settle = async () => { await flushPromises(); await new Promise(resolve => setTimeout(resolve, 0)) }

async function choose(w: VueWrapper, testId: string, value: string) {
  const select = w.get(`[data-testid="${testId}"]`)
  await select.get('.select-trigger').trigger('click')
  await settle()
  await select.get(`[role="option"][data-value="${value}"]`).trigger('click')
  await settle()
}

const roster = (w: VueWrapper) => w.get('[data-testid="members-roster"]')
const rowOf = (w: VueWrapper, name: string) => roster(w).findAll('tbody tr').find(r => r.text().includes(name))!
const headerCount = (w: VueWrapper) => w.get('[data-testid="page-header-count"]').text()
const addMemberButton = (w: VueWrapper) => w.findAll('button').find(b => b.text() === 'Add member')!

beforeEach(() => {
  vi.clearAllMocks()
  auth.user.value = { ...VIEWER }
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
    expect(auth.ensureLoaded).toHaveBeenCalled()
    expect(listSpaceMembers).toHaveBeenCalledWith('tech')
    const text = roster(w).text()
    expect(text).toContain('bob')
    expect(text).toContain('carol')
  })

  it('has one page heading, "Members", from the shared header', async () => {
    const w = mountSpace()
    await flushPromises()
    const headings = w.findAll('h1')
    expect(headings).toHaveLength(1)
    expect(headings[0]!.text()).toBe('Members')
    expect(w.find('h2').exists()).toBe(false)
  })

  it('shows the viewer as the only member, marked You, without a role select or Remove, counted as "1 member"', async () => {
    vi.mocked(listSpaceMembers).mockResolvedValue([ME])
    const w = mountSpace()
    await flushPromises()
    const rows = roster(w).findAll('tbody tr')
    expect(rows).toHaveLength(1)
    expect(rows[0]!.text()).toContain('me')
    expect(rows[0]!.text()).toContain('You')
    expect(rows[0]!.text()).toContain('Space admin')
    expect(w.find('[data-testid="role-select-1"]').exists()).toBe(false)
    expect(w.find('[data-testid="remove-1"]').exists()).toBe(false)
    expect(headerCount(w)).toBe('1 member')
  })

  it('counts the viewer and two others as "3 members" and offers a role select only on the others', async () => {
    vi.mocked(listSpaceMembers).mockResolvedValue([
      ME,
      { user_id: 2, username: 'bob', role: 'author' },
      { user_id: 3, username: 'carol', role: 'editor' },
    ])
    const w = mountSpace()
    await flushPromises()
    expect(headerCount(w)).toBe('3 members')
    expect(w.find('[data-testid="role-select-1"]').exists()).toBe(false)
    expect(w.find('[data-testid="role-select-2"]').exists()).toBe(true)
    expect(w.find('[data-testid="role-select-3"]').exists()).toBe(true)
    expect(rowOf(w, 'bob').text()).not.toContain('You')
  })

  it('offers the four roles by name in the role select, showing the current one', async () => {
    vi.mocked(listSpaceMembers).mockResolvedValue([
      { user_id: 2, username: 'bob', role: 'space-admin' },
    ])
    const w = mountSpace()
    await flushPromises()
    const select = w.get('[data-testid="role-select-2"]')
    expect(select.get('.select-trigger').text()).toBe('Space admin')
    expect(select.findAll('[role="option"]').map(o => o.text())).toEqual(['Reader', 'Author', 'Editor', 'Space admin'])
    expect(roster(w).find('select').exists()).toBe(false)
  })

  it('changing a role through the select calls setSpacePermission once and updates the row', async () => {
    vi.mocked(listSpaceMembers).mockResolvedValue([
      ME,
      { user_id: 2, username: 'bob', role: 'author' },
    ])
    vi.mocked(setSpacePermission).mockResolvedValue({ user_id: 2, space_slug: 'tech', role: 'editor' })
    const w = mountSpace()
    await flushPromises()
    await choose(w, 'role-select-2', 'editor')
    expect(setSpacePermission).toHaveBeenCalledTimes(1)
    expect(setSpacePermission).toHaveBeenCalledWith('tech', 2, 'editor')
    expect(w.get('[data-testid="role-select-2"] .select-trigger').text()).toBe('Editor')
  })

  it('does not call setSpacePermission when the role is unchanged', async () => {
    vi.mocked(listSpaceMembers).mockResolvedValue([
      { user_id: 2, username: 'bob', role: 'author' },
    ])
    const w = mountSpace()
    await flushPromises()
    await choose(w, 'role-select-2', 'author')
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

  it('draws the Remove button on the danger tint on hover, not in a fixed red', async () => {
    vi.mocked(listSpaceMembers).mockResolvedValue([{ user_id: 2, username: 'bob', role: 'author' }])
    const w = mountSpace()
    await flushPromises()
    const classes = w.get('[data-testid="remove-2"]').classes()
    expect(classes).toEqual(expect.arrayContaining(['hover:bg-admin-danger-soft', 'hover:text-admin-danger-text']))
    expect(classes.filter(c => /red/.test(c))).toEqual([])
  })

  it('Add member opens a dialog; a successful add closes it and lists the new member', async () => {
    vi.mocked(listSpaceMembers).mockResolvedValue([ME])
    vi.mocked(inviteSpaceMember).mockResolvedValue([
      ME,
      { user_id: 9, username: 'newbie', role: 'editor' },
    ])
    const w = mountSpace()
    await flushPromises()
    expect(w.find('dialog').exists()).toBe(false)
    expect(w.find('[data-testid="invite-username"]').exists()).toBe(false)
    await addMemberButton(w).trigger('click')
    const dialog = w.get('dialog')
    expect(dialog.get('h2').text()).toBe('Add member')
    expect(w.get('[data-testid="invite-add"]').attributes('disabled')).toBeDefined()
    expect(w.get('[data-testid="invite-role"] .select-trigger').text()).toBe('Author')
    expect(w.get('[data-testid="invite-role"]').findAll('[role="option"]').map(o => o.text())).toEqual(['Reader', 'Author', 'Editor', 'Space admin'])
    await w.get('[data-testid="invite-username"]').setValue('newbie')
    await choose(w, 'invite-role', 'editor')
    await w.get('[data-testid="invite-add"]').trigger('click')
    await flushPromises()
    expect(inviteSpaceMember).toHaveBeenCalledWith('tech', 'newbie', 'editor')
    expect(w.find('dialog').exists()).toBe(false)
    expect(roster(w).text()).toContain('newbie')
    expect(headerCount(w)).toBe('2 members')
  })

  it('Enter in the username field adds the member', async () => {
    vi.mocked(inviteSpaceMember).mockResolvedValue([{ user_id: 9, username: 'newbie', role: 'author' }])
    const w = mountSpace()
    await flushPromises()
    await addMemberButton(w).trigger('click')
    const input = w.get('[data-testid="invite-username"]')
    await input.setValue('newbie')
    await input.trigger('keydown', { key: 'Enter' })
    await flushPromises()
    expect(inviteSpaceMember).toHaveBeenCalledWith('tech', 'newbie', 'author')
  })

  it('a failed add keeps the dialog open and shows the error in it', async () => {
    vi.mocked(inviteSpaceMember).mockRejectedValue(new Error('No such user'))
    const w = mountSpace()
    await flushPromises()
    await addMemberButton(w).trigger('click')
    await w.get('[data-testid="invite-username"]').setValue('ghost')
    await w.get('[data-testid="invite-add"]').trigger('click')
    await flushPromises()
    const dialog = w.get('dialog')
    expect(dialog.text()).toContain('No such user')
    expect(w.find('[data-testid="members-error"]').exists()).toBe(false)
  })

  it('says "No members yet." when the list is empty', async () => {
    const w = mountSpace()
    await flushPromises()
    expect(roster(w).text()).toContain('No members yet.')
    expect(headerCount(w)).toBe('0 members')
  })

  it('shows no member count while the list loads', async () => {
    vi.mocked(listSpaceMembers).mockReturnValue(new Promise(() => {}))
    const w = mountSpace()
    await flushPromises()
    expect(w.find('[data-testid="page-header-count"]').exists()).toBe(false)
  })

  it('shows no member count when the list fails to load', async () => {
    vi.mocked(listSpaceMembers).mockRejectedValue(new Error('boom'))
    const w = mountSpace()
    await flushPromises()
    expect(w.find('[data-testid="page-header-count"]').exists()).toBe(false)
  })

  it('offers no role select or Remove on any row until the signed-in user is known', async () => {
    // Until /auth/me answers, nobody is signed in as far as the page knows.
    auth.user.value = null
    let signIn!: () => void
    auth.ensureLoaded.mockReturnValueOnce(new Promise<void>(resolve => {
      signIn = () => { auth.user.value = { ...VIEWER }; resolve() }
    }))
    vi.mocked(listSpaceMembers).mockResolvedValue([ME, { user_id: 2, username: 'bob', role: 'author' }])
    const w = mountSpace()
    await flushPromises()
    expect(roster(w).text()).toContain('me')
    expect(w.find('[data-testid="role-select-1"]').exists()).toBe(false)
    expect(w.find('[data-testid="remove-1"]').exists()).toBe(false)
    signIn()
    await flushPromises()
    expect(w.find('[data-testid="role-select-1"]').exists()).toBe(false)
    expect(w.find('[data-testid="remove-1"]').exists()).toBe(false)
    expect(w.find('[data-testid="role-select-2"]').exists()).toBe(true)
  })

  it('offers no role select or Remove on any row when the signed-in user cannot be loaded', async () => {
    // loadUser swallows an /auth/me failure: ensureLoaded resolves and user stays null.
    auth.user.value = null
    vi.mocked(listSpaceMembers).mockResolvedValue([ME, { user_id: 2, username: 'bob', role: 'author' }])
    const w = mountSpace()
    await flushPromises()
    expect(roster(w).text()).toContain('bob')
    expect(w.find('[data-testid="role-select-1"]').exists()).toBe(false)
    expect(w.find('[data-testid="remove-1"]').exists()).toBe(false)
    expect(w.find('[data-testid="role-select-2"]').exists()).toBe(false)
    expect(w.find('[data-testid="remove-2"]').exists()).toBe(false)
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
