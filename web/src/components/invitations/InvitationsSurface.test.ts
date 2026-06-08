import { describe, it, expect, vi, afterEach } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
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
  layout: null, cover: null, cover_display: null, cover_remix_id: null,
  visibility: 'public', default_visibility: null, default_license: null,
  backend_name: null, git_remote: null,
}

const i18n = createI18n({
  legacy: false,
  locale: 'en',
  messages: {
    en: {
      roles: {
        user: 'User',
        admin: 'Admin',
        reader: 'Reader',
        author: 'Author',
        editor: 'Editor',
        'space-admin': 'Space admin',
      },
    },
  },
})

function mountSurface(scope: SpaceInfo | null) {
  return mount(InvitationsSurface, {
    props: { scope },
    global: { plugins: [i18n], stubs: { teleport: true } },
  })
}

describe('InvitationsSurface', () => {
  afterEach(() => vi.clearAllMocks())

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
})
