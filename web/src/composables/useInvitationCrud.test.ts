import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { ref, defineComponent, h } from 'vue'
import { mount, flushPromises } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { SpaceInfo } from '@/api/types'

// Mock the client so we can assert which list fn the composable calls.
const listInvitations = vi.fn(async () => ({ invitations: [], counts: { active: 0, used: 0, expired: 0 } }))
const listSpaceInvitations = vi.fn(async (_space?: string) => ({ invitations: [], counts: { active: 0, used: 0, expired: 0 } }))
vi.mock('@/api/client', () => ({
  listInvitations: () => listInvitations(),
  listSpaceInvitations: (space: string) => listSpaceInvitations(space),
  revokeInvitation: vi.fn(async () => {}),
  revokeSpaceInvitation: vi.fn(async () => {}),
  purgeExpiredInvitations: vi.fn(async () => {}),
  listInvitationThemes: vi.fn(async () => []),
  listSpaces: vi.fn(async () => []),
}))

import { useInvitationCrud } from './useInvitationCrud'
import { useInvitationsI18n } from './useInvitationsI18n'

const techScope: SpaceInfo = {
  slug: 'tech', name: 'Tech', description: null, theme: null, space_type: 'blog',
  category_count: 0,
  layout: null, cover: null, cover_remix_id: null,
  visibility: 'public', default_visibility: null, default_license: null,
  backend_name: null, git_remote: null,
}

/** Mount a minimal component that calls the composable — provides the Vue
 *  instance context that onMounted (via usePageLoad) requires. */
function mountWithCrud(scope: SpaceInfo | null) {
  const scopeRef = ref(scope)
  let crud: ReturnType<typeof useInvitationCrud> | undefined
  const TestComponent = defineComponent({
    setup() {
      crud = useInvitationCrud(useInvitationsI18n().t, scopeRef)
      return () => h('div')
    },
  })
  mount(TestComponent, { global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] } })
  return { crud: crud!, scopeRef }
}

describe('useInvitationCrud scope', () => {
  beforeEach(() => { listInvitations.mockClear(); listSpaceInvitations.mockClear() })
  afterEach(() => vi.clearAllMocks())

  it('null scope loads instance invitations', async () => {
    mountWithCrud(null)
    await flushPromises()
    expect(listInvitations).toHaveBeenCalled()
    expect(listSpaceInvitations).not.toHaveBeenCalled()
  })

  it('space scope loads only that space', async () => {
    mountWithCrud(techScope)
    await flushPromises()
    expect(listSpaceInvitations).toHaveBeenCalledWith('tech')
    expect(listInvitations).not.toHaveBeenCalled()
  })
})
