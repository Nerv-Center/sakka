import { describe, it, expect, vi, afterEach } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { SpaceInfo, InvitationEntry } from '@/api/types'

const techInvite: InvitationEntry = {
  token_hash: 'h1', email: null, role: 'author', invited_by: null,
  created_at: 1, expires_at: 9_999_999_999, used_at: null,
  identity_type: null, identity_value: null, scope_type: 'space',
  scope_value: 'tech', max_uses: 1, use_count: 0, theme: null, message: null,
  redeemers: [{ user_id: 7, username: 'joiner', redeemed_at: 2 }],
}

// Mock the client: space list returns the one tech invite.
vi.mock('@/api/client', () => ({
  listInvitations: vi.fn(async () => ({ invitations: [], counts: { active: 0, used: 0, expired: 0 } })),
  listSpaceInvitations: vi.fn(async () => ({ invitations: [techInvite], counts: { active: 1, used: 0, expired: 0 } })),
  createInvitation: vi.fn(), createSpaceInvitation: vi.fn(),
  revokeInvitation: vi.fn(), revokeSpaceInvitation: vi.fn(),
  updateInvitation: vi.fn(), purgeExpiredInvitations: vi.fn(),
  listInvitationThemes: vi.fn(async () => []),
}))

import InvitationsSurface from './InvitationsSurface.vue'

const techScope: SpaceInfo = {
  slug: 'tech', name: 'Tech', description: null, theme: null, space_type: 'blog',
  category_count: 0,
  layout: null, cover: null, cover_remix_id: null,
  visibility: 'public', default_visibility: null, default_license: null,
  backend_name: null, git_remote: null,
}

const i18n = createI18n({
  legacy: false,
  locale: 'en',
  fallbackLocale: 'en',
  messages: { en },
})

function mountSurface(scope: SpaceInfo | null) {
  return mount(InvitationsSurface, {
    props: { scope },
    global: { plugins: [i18n], stubs: { teleport: true } },
  })
}

describe('InvitationsSurface', () => {
  afterEach(() => vi.clearAllMocks())

  it('names the invitation role in the table', async () => {
    const w = mountSurface(techScope)
    await new Promise(r => setTimeout(r, 0))
    await w.vm.$nextTick()
    expect(w.text()).toContain('Author')
    expect(w.text()).not.toContain('author')
  })

  it('space scope renders the space name in the header', async () => {
    const w = mountSurface(techScope)
    await new Promise(r => setTimeout(r, 0))
    await w.vm.$nextTick()
    expect(w.text()).toContain('Tech')
  })

  it('space scope offers per-space role options (author), not system roles', async () => {
    const w = mountSurface(techScope)
    await new Promise(r => setTimeout(r, 0))
    await w.vm.$nextTick()
    const optionValues = w.findAll('option').map(o => o.attributes('value'))
    expect(optionValues).toContain('author')
    expect(optionValues).toContain('space-admin')
    expect(optionValues).not.toContain('admin') // no system role in a space
  })

  // Issue 2: instance-only actions must not appear in space scope -------

  it('space scope: Purge button is not rendered even when expired > 0', async () => {
    // The mock returns counts: { active: 1, used: 0, expired: 0 }; override to
    // give expired > 0 so we can confirm the guard hides the button.
    const { listSpaceInvitations } = await import('@/api/client')
    vi.mocked(listSpaceInvitations).mockResolvedValueOnce({
      invitations: [techInvite],
      counts: { active: 0, used: 0, expired: 3 },
    })
    const w = mountSurface(techScope)
    await new Promise(r => setTimeout(r, 0))
    await w.vm.$nextTick()
    // The purge button carries title="Purge expired" — must not exist in space scope.
    expect(w.find('[title="Purge expired"]').exists()).toBe(false)
  })

  it('instance scope: Purge button IS rendered when expired > 0', async () => {
    const { listInvitations } = await import('@/api/client')
    vi.mocked(listInvitations).mockResolvedValueOnce({
      invitations: [],
      counts: { active: 0, used: 0, expired: 2 },
    })
    const w = mountSurface(null)
    await new Promise(r => setTimeout(r, 0))
    await w.vm.$nextTick()
    expect(w.find('[title="Purge expired"]').exists()).toBe(true)
  })
})

it('keeps used invitation details accessible in the narrow card layout', async () => {
  const width = vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockReturnValue(500)
  const { listSpaceInvitations } = await import('@/api/client')
  vi.mocked(listSpaceInvitations).mockResolvedValueOnce({
    invitations: [{ ...techInvite, use_count: 1 }],
    counts: { active: 0, used: 1, expired: 0 },
  })
  const w = mountSurface(techScope)
  try {
    await flushPromises()
    expect(w.find('table').exists()).toBe(false)
    const details = w.findAll('button').find(button => button.text() === 'Details')
    expect(details).toBeDefined()
    await details!.trigger('click')
    expect(w.get('[data-testid="invitation-panel"] h2').text()).toBe('Invitation details')
    expect(w.get('[data-testid="invitation-panel"]').text()).toContain('joiner')
  } finally {
    w.unmount()
    width.mockRestore()
  }
})


it.each([500, 1200])('keeps create failures with the invitation form at width %i', async (surfaceWidth) => {
  const width = vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockReturnValue(surfaceWidth)
  const { createInvitation } = await import('@/api/client')
  vi.mocked(createInvitation).mockRejectedValueOnce(new Error('Try again later'))
  const w = mountSurface(null)
  try {
    await flushPromises()
    const open = w.findAll('button').find(button => button.text() === 'New invitation')
    await open!.trigger('click')
    const panel = w.get('[data-testid="invitation-panel"]')
    await panel.findAll('button').find(button => button.text() === 'Create')!.trigger('click')
    await flushPromises()
    expect(panel.text()).toContain('Try again later')
    expect(w.get('[data-testid="invitations-list"]').text()).not.toContain('Try again later')
    await panel.findAll('button').find(button => button.text() === 'Dismiss')!.trigger('click')
    expect(panel.text()).not.toContain('Try again later')
  } finally {
    w.unmount()
    width.mockRestore()
  }
})
