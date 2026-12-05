import { afterEach, expect, it, vi } from 'vitest'
import { mount, flushPromises, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { InvitationEntry, SpaceInfo } from '@/api/types'
import { formatDate, formatDateTime } from '@/utils/time-format'
import { visibleStrings } from '@/components/editor/visible-strings'
import source from '@/i18n/locales/invitations.en.json?raw'

// Key-name locale: every message in the invitations file renders as its own key, so a string on the screen that
// bypasses the locale file shows up as English. The build compiles locale JSON to message ASTs.
vi.mock('@/i18n/locales/invitations.en.json', async importOriginal => {
  const keyed = (value: unknown, path: string): unknown => {
    if (typeof value === 'string') return path
    const node = value as Record<string, unknown>
    if ('body' in node) return { ...node, body: { type: 2, static: path } }
    return Object.fromEntries(Object.entries(node).map(([key, child]) => [key, keyed(child, path ? `${path}.${key}` : key)]))
  }
  const original = await importOriginal<{ default: object }>()
  return { default: keyed(original.default, '') }
})
vi.mock('mood-web/vue', async importOriginal => {
  const { shallowRef } = await import('vue')
  return { ...await importOriginal<typeof import('mood-web/vue')>(), useDialog: () => ({ controller: shallowRef(null) }) }
})

const NOW = Math.floor(Date.now() / 1000)
function invite(over: Partial<InvitationEntry>): InvitationEntry {
  return {
    token_hash: 'h', email: null, role: 'user', invited_by: null, created_at: NOW - 86_400, expires_at: NOW + 86_400 * 3,
    used_at: null, identity_type: null, identity_value: null, scope_type: 'site', scope_value: null, max_uses: 1,
    use_count: 0, theme: null, message: 'Hello there', ...over,
  }
}
const invitations = [
  invite({ token_hash: 'site-link', max_uses: 999_999 }),
  invite({ token_hash: 'email-tech', identity_type: 'email', identity_value: 'mira@example.org', email: 'mira@example.org', scope_type: 'space', scope_value: 'tech', redeemers: [{ user_id: 7, username: 'joiner', redeemed_at: NOW }] }),
  invite({ token_hash: 'used-cat', scope_type: 'category', scope_value: 'tech/general', use_count: 1 }),
  invite({ token_hash: 'expired-gone', scope_type: 'space', scope_value: 'gone', expires_at: NOW - 86_400 }),
]

vi.mock('@/api/client', () => ({
  listInvitations: vi.fn(), listSpaceInvitations: vi.fn(),
  listSpaces: vi.fn(async () => [{ slug: 'tech', name: 'Tech' }]),
  createInvitation: vi.fn(), createSpaceInvitation: vi.fn(),
  revokeInvitation: vi.fn(), revokeSpaceInvitation: vi.fn(),
  updateInvitation: vi.fn(), purgeExpiredInvitations: vi.fn(),
  listInvitationThemes: vi.fn(async () => [{ id: 'paper', name: 'Paper' }]),
}))

import { listInvitations, listSpaceInvitations, createInvitation, createSpaceInvitation, revokeInvitation } from '@/api/client'
import InvitationsSurface from './InvitationsSurface.vue'

const techScope = { slug: 'tech', name: 'Tech' } as SpaceInfo

// Key paths of a locale tree; a leaf is a string, or a compiled message with a body.
function leaves(value: object, path = ''): string[] {
  return Object.entries(value).flatMap(([key, child]) => {
    const at = path ? `${path}.${key}` : key
    return typeof child === 'string' || 'body' in child ? [at] : leaves(child as object, at)
  })
}
const i18n = () => createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })
const shared = i18n().global.t
const keys = new Set(leaves(JSON.parse(source)))
// Shared admin strings stay in the global messages.
const global = new Set((['common', 'roles', 'ui'] as const).flatMap(area => leaves(en[area], area)).map(key => shared(key)))
const data = new Set([
  'mira@example.org', 'Tech', 'gone', 'joiner', 'Paper', 'Hello there', `${window.location.origin}/invite/raw-token`,
  ...invitations.flatMap(i => [i.token_hash, formatDate(i.created_at, 'en'), formatDate(i.expires_at, 'en'), formatDateTime(i.expires_at, 'en')]),
  formatDate(NOW, 'en'),
])
// Counts are data too, and the phone sort list marks the sorted column with an arrow.
const unexplained = (strings: string[]) => strings.map(s => s.replace(/ [↑↓]$/, ''))
  .filter(s => !keys.has(s) && !global.has(s) && !data.has(s) && !/^\d+$/.test(s))

const wrappers: VueWrapper[] = []
afterEach(() => { wrappers.splice(0).forEach(w => w.unmount()); vi.restoreAllMocks(); vi.clearAllMocks() })

async function mountSurface(scope: SpaceInfo | null, width?: number) {
  if (width !== undefined) vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockReturnValue(width)
  const w = mount(InvitationsSurface, {
    props: { scope },
    global: { plugins: [i18n()], stubs: { teleport: true } },
  })
  wrappers.push(w)
  await flushPromises()
  return w
}
const click = async (w: VueWrapper, text: string) => {
  await w.findAll('button').find(b => b.text() === text)!.trigger('click')
  await flushPromises()
}

it.each([[null, 1200], [null, 500], [techScope, 1200]] as const)('takes every visible string from the locale file (scope %o, width %i)', async (scope, width) => {
  vi.mocked(listInvitations).mockResolvedValue({ invitations, counts: { active: 2, used: 1, expired: 1 } })
  vi.mocked(listSpaceInvitations).mockResolvedValue({ invitations, counts: { active: 2, used: 1, expired: 1 } })
  vi.mocked(createInvitation).mockResolvedValue({ token: 'raw-token', token_hash: 'new', expires_at: NOW } as never)
  vi.mocked(createSpaceInvitation).mockResolvedValue({ token: 'raw-token', token_hash: 'new', expires_at: NOW } as never)
  const w = await mountSurface(scope, width)
  const seen: string[] = visibleStrings(w.element as Element)

  // The details panel, with its edit form at instance scope.
  if (width > 1000) await w.get('tr[data-row-key="email-tech"] td').trigger('click')
  else await click(w, 'details')
  await flushPromises()
  seen.push(...visibleStrings(w.element as Element))
  if (!scope) {
    await click(w, shared('common.edit'))
    seen.push(...visibleStrings(w.element as Element))
    await click(w, shared('common.cancel'))
  }

  // The dialog, with Email delivery, More options and a created invitation.
  await click(w, 'newInvitation')
  await click(w, 'delivery.email')
  await click(w, 'moreOptions')
  await click(w, 'create')
  expect(w.get('dialog').text()).toContain('created.title')
  seen.push(...visibleStrings(w.element as Element))

  expect(seen.length).toBeGreaterThan(20)
  expect(unexplained(seen)).toEqual([])
})

it('takes the empty list and error texts from the locale file', async () => {
  vi.mocked(listInvitations).mockResolvedValue({ invitations: [invitations[0]!], counts: { active: 1, used: 0, expired: 0 } })
  vi.mocked(revokeInvitation).mockRejectedValueOnce(new Error())
  const w = await mountSurface(null)
  await click(w, 'revoke')
  const question = visibleStrings(w.element as Element)
  await w.get('[data-testid="confirm-modal-confirm"]').trigger('click')
  await flushPromises()
  const strings = visibleStrings(w.element as Element)
  expect(strings).toContain('errors.revoke')
  await w.findAll('[role="tab"]')[2]!.trigger('click')
  await flushPromises()
  const empty = visibleStrings(w.element as Element)
  expect(empty).toContain('empty.used')
  expect(unexplained([...question, ...strings, ...empty])).toEqual([])
})
