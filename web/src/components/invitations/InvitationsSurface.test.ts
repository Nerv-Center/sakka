import { describe, it, expect, vi, afterEach } from 'vitest'
import { mount, flushPromises, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { SpaceInfo, InvitationEntry } from '@/api/types'
import { formatDate } from '@/utils/time-format'

const NOW = Math.floor(Date.now() / 1000)
const DAY = 86_400

function invite(over: Partial<InvitationEntry>): InvitationEntry {
  return {
    token_hash: 'h', email: null, role: 'user', invited_by: null,
    created_at: NOW - DAY, expires_at: NOW + 2 * DAY + 3600, used_at: null,
    identity_type: null, identity_value: null, scope_type: 'site',
    scope_value: null, max_uses: 1, use_count: 0, theme: null, message: null,
    ...over,
  }
}

const techInvite = invite({
  token_hash: 'h1', role: 'author', scope_type: 'space', scope_value: 'tech',
  redeemers: [{ user_id: 7, username: 'joiner', redeemed_at: 2 }],
})

// Instance scope: one of each status and every scope kind.
const siteLink = invite({ token_hash: 'site-link' })
const emailToTech = invite({ token_hash: 'email-tech', identity_type: 'email', identity_value: 'mira@example.org', email: 'mira@example.org', role: 'admin', scope_type: 'space', scope_value: 'tech' })
const usedCategory = invite({ token_hash: 'used-cat', scope_type: 'category', scope_value: 'tech/general', use_count: 1 })
const expiredGone = invite({ token_hash: 'expired-gone', scope_type: 'space', scope_value: 'gone', max_uses: 5, expires_at: NOW - 3 * DAY })
const instanceInvites = [siteLink, emailToTech, usedCategory, expiredGone]

vi.mock('@/api/client', () => ({
  listInvitations: vi.fn(async () => ({ invitations: [], counts: { active: 0, used: 0, expired: 0 } })),
  listSpaceInvitations: vi.fn(async () => ({ invitations: [techInvite], counts: { active: 1, used: 0, expired: 0 } })),
  listSpaces: vi.fn(async () => [{ slug: 'tech', name: 'Tech' }]),
  createInvitation: vi.fn(), createSpaceInvitation: vi.fn(),
  revokeInvitation: vi.fn(), revokeSpaceInvitation: vi.fn(),
  updateInvitation: vi.fn(), purgeExpiredInvitations: vi.fn(),
  listInvitationThemes: vi.fn(async () => []),
}))
// happy-dom has no modal <dialog>; the dialog's own behaviour is mood-web's and tested there.
vi.mock('mood-web/vue', async importOriginal => {
  const { shallowRef } = await import('vue')
  return { ...await importOriginal<typeof import('mood-web/vue')>(), useDialog: () => ({ controller: shallowRef(null) }) }
})

import { listInvitations, listSpaceInvitations, listSpaces, createInvitation, revokeInvitation, updateInvitation, purgeExpiredInvitations } from '@/api/client'
import InvitationsSurface from './InvitationsSurface.vue'

const techScope: SpaceInfo = {
  slug: 'tech', name: 'Tech', description: null, theme: null, space_type: 'blog',
  category_count: 0,
  layout: null, cover: null, cover_remix_id: null,
  visibility: 'public', default_visibility: null, default_license: null,
  backend_name: null, git_remote: null,
}

const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })

const wrappers: VueWrapper[] = []
afterEach(() => {
  wrappers.splice(0).forEach(w => w.unmount())
  vi.restoreAllMocks()
  vi.clearAllMocks()
})

async function mountSurface(scope: SpaceInfo | null, width?: number) {
  if (width !== undefined) vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockReturnValue(width)
  const w = mount(InvitationsSurface, {
    props: { scope },
    global: { plugins: [i18n], stubs: { teleport: true } },
  })
  wrappers.push(w)
  await flushPromises()
  return w
}

function withInstanceInvites() {
  vi.mocked(listInvitations).mockResolvedValueOnce({ invitations: instanceInvites, counts: { active: 2, used: 1, expired: 1 } })
}

const button = (w: VueWrapper, text: string) => w.findAll('button').find(b => b.text() === text)
const confirmModal = (w: VueWrapper) => w.find('[data-testid="confirm-modal-confirm"]')
async function answer(w: VueWrapper, choice: 'confirm' | 'cancel') {
  await w.get(`[data-testid="confirm-modal-${choice}"]`).trigger('click')
  await flushPromises()
}
const scopeCell = (w: VueWrapper, key: string) => w.get(`tr[data-row-key="${key}"]`).findAll('td')[2]!.text()

describe('InvitationsSurface', () => {
  it('names the invitation role in the table', async () => {
    const w = await mountSurface(techScope)
    expect(w.get('tr[data-row-key="h1"]').text()).toContain('Author')
    expect(w.get('tr[data-row-key="h1"]').text()).not.toContain('author')
  })

  it('puts the space name in the title in space scope', async () => {
    const w = await mountSurface(techScope)
    expect(w.get('h1').text()).toBe('Invitations in Tech')
  })

  it('shows the counts line and New invitation in the page header', async () => {
    withInstanceInvites()
    const w = await mountSurface(null)
    expect(w.get('h1').text()).toBe('Invitations')
    expect(w.text()).toContain('2 active, 1 used, 1 expired')
    expect(button(w, 'New invitation')).toBeDefined()
  })

  it('shows tab counts that match the invitations', async () => {
    withInstanceInvites()
    const w = await mountSurface(null)
    expect(w.findAll('[role="tab"]').map(tab => tab.text())).toEqual(['All 4', 'Active 2', 'Used 1', 'Expired 1'])
    await w.findAll('[role="tab"]')[3]!.trigger('click')
    expect(w.findAll('tbody tr[data-row-key]').map(row => row.attributes('data-row-key'))).toEqual(['expired-gone'])
  })

  it('shows Entire site, the space name, and the space name before a category path', async () => {
    withInstanceInvites()
    const w = await mountSurface(null)
    expect(listSpaces).toHaveBeenCalledOnce()
    expect(scopeCell(w, 'site-link')).toBe('Entire site')
    expect(scopeCell(w, 'email-tech')).toBe('Tech')
    expect(scopeCell(w, 'used-cat')).toBe('Tech / general')
    // A deleted space has no name to show.
    expect(scopeCell(w, 'expired-gone')).toBe('gone')
  })

  it('falls back to the slug without an error when the spaces cannot be read', async () => {
    withInstanceInvites()
    vi.mocked(listSpaces).mockRejectedValueOnce(new Error('offline'))
    const w = await mountSurface(null)
    expect(scopeCell(w, 'email-tech')).toBe('tech')
    expect(w.find('[role="alert"]').exists()).toBe(false)
    expect(w.text()).not.toContain('offline')
  })

  it('uses the scope name in space scope without reading the space list', async () => {
    const w = await mountSurface(techScope)
    expect(listSpaces).not.toHaveBeenCalled()
    expect(scopeCell(w, 'h1')).toBe('Tech')
  })

  it('shows the recipient, uses and expiry date in each row', async () => {
    withInstanceInvites()
    const w = await mountSurface(null)
    const link = w.get('tr[data-row-key="site-link"]').findAll('td')
    expect(link[0]!.get('button').text()).toBe('Link')
    expect(link[0]!.text()).toContain(`Created ${formatDate(siteLink.created_at, 'en')}`)
    expect(link[4]!.text()).toBe('0 of 1')
    expect(link[5]!.text()).toBe(formatDate(siteLink.expires_at, 'en'))
    const expired = w.get('tr[data-row-key="expired-gone"]').findAll('td')
    expect(expired[0]!.text()).toContain('Link')
    expect(expired[3]!.text()).toBe('Expired')
    expect(expired[5]!.text()).toBe(formatDate(expiredGone.expires_at, 'en'))
    expect(w.get('tr[data-row-key="email-tech"]').findAll('td')[0]!.text()).toContain('mira@example.org')
  })

  it('offers a labelled Revoke in active rows only', async () => {
    withInstanceInvites()
    vi.mocked(revokeInvitation).mockResolvedValueOnce(undefined as never)
    const w = await mountSurface(null)
    const revokes = (key: string) => w.get(`tr[data-row-key="${key}"]`).findAll('button').filter(b => b.text() === 'Revoke')
    expect(revokes('used-cat')).toHaveLength(0)
    expect(revokes('expired-gone')).toHaveLength(0)
    await revokes('site-link')[0]!.trigger('click')
    await flushPromises()
    expect(w.find('[data-testid="invitation-panel"]').exists()).toBe(false)
    expect(revokeInvitation).not.toHaveBeenCalled()
    await answer(w, 'confirm')
    expect(revokeInvitation).toHaveBeenCalledExactlyOnceWith('site-link')
  })

  it('asks before revoking and Cancel sends nothing', async () => {
    withInstanceInvites()
    const w = await mountSurface(null)
    expect(confirmModal(w).exists()).toBe(false)
    await w.get('tr[data-row-key="email-tech"]').findAll('button').find(b => b.text() === 'Revoke')!.trigger('click')
    expect(w.get('dialog').text()).toContain('Revoke invitation')
    expect(w.get('dialog').text()).toContain('mira@example.org')
    await answer(w, 'cancel')
    expect(confirmModal(w).exists()).toBe(false)
    expect(revokeInvitation).not.toHaveBeenCalled()
  })

  it('names the link invitation in the revoke question', async () => {
    withInstanceInvites()
    const w = await mountSurface(null)
    await w.get('tr[data-row-key="site-link"]').findAll('button').find(b => b.text() === 'Revoke')!.trigger('click')
    expect(w.get('dialog').text()).toContain('Revoke this link invitation?')
  })

  it('asks before revoking from the details panel', async () => {
    withInstanceInvites()
    const w = await mountSurface(null)
    await w.get('tr[data-row-key="email-tech"] td').trigger('click')
    await w.get('[data-testid="invitation-panel"]').findAll('button').find(b => b.text() === 'Revoke')!.trigger('click')
    expect(revokeInvitation).not.toHaveBeenCalled()
    await answer(w, 'confirm')
    expect(revokeInvitation).toHaveBeenCalledExactlyOnceWith('email-tech')
    expect(w.find('[data-testid="invitation-panel"]').exists()).toBe(false)
  })

  it('names the row in the Revoke and recipient buttons', async () => {
    withInstanceInvites()
    const w = await mountSurface(null)
    const labels = (key: string) => w.get(`tr[data-row-key="${key}"]`).findAll('button').map(b => b.attributes('aria-label'))
    expect(labels('email-tech')).toEqual(['Open invitation for mira@example.org', 'Revoke invitation for mira@example.org'])
    expect(labels('site-link')).toEqual(['Open invitation for link invitation', 'Revoke invitation for link invitation'])
  })

  it('names the scope type when a scoped invitation has no target', async () => {
    vi.mocked(listInvitations).mockResolvedValueOnce({ invitations: [invite({ token_hash: 'bare', scope_type: 'category', scope_value: null })], counts: { active: 1, used: 0, expired: 0 } })
    const w = await mountSurface(null)
    expect(scopeCell(w, 'bare')).toBe('Category')
  })

  it('offers Purge expired at instance scope when invitations have expired', async () => {
    withInstanceInvites()
    const w = await mountSurface(null)
    expect(button(w, 'Purge expired')).toBeDefined()
  })

  it('asks before purging expired invitations, and Cancel purges nothing', async () => {
    withInstanceInvites()
    const w = await mountSurface(null)
    await button(w, 'Purge expired')!.trigger('click')
    expect(w.get('dialog').text()).toContain('Purge expired invitations')
    expect(w.get('dialog').text()).toContain('Delete 1 expired invitation? This cannot be undone.')
    await answer(w, 'cancel')
    expect(purgeExpiredInvitations).not.toHaveBeenCalled()
    await button(w, 'Purge expired')!.trigger('click')
    await answer(w, 'confirm')
    expect(purgeExpiredInvitations).toHaveBeenCalledOnce()
  })

  it('does not offer Purge expired when nothing has expired', async () => {
    const w = await mountSurface(null)
    expect(button(w, 'Purge expired')).toBeUndefined()
  })

  it('does not offer Purge expired in space scope', async () => {
    vi.mocked(listSpaceInvitations).mockResolvedValueOnce({ invitations: [techInvite], counts: { active: 0, used: 0, expired: 3 } })
    const w = await mountSurface(techScope)
    expect(button(w, 'Purge expired')).toBeUndefined()
  })
})

describe('New invitation dialog', () => {
  it('opens the dialog and Cancel closes it without a request', async () => {
    const w = await mountSurface(null)
    expect(w.find('dialog').exists()).toBe(false)
    await button(w, 'New invitation')!.trigger('click')
    const dialog = w.get('dialog')
    expect(dialog.get('h2').text()).toBe('New invitation')
    expect(dialog.text()).toContain('More options')
    await dialog.findAll('button').find(b => b.text() === 'Cancel')!.trigger('click')
    expect(w.find('dialog').exists()).toBe(false)
    expect(createInvitation).not.toHaveBeenCalled()
  })

  it('offers per-space roles and names the space in space scope', async () => {
    const w = await mountSurface(techScope)
    await button(w, 'New invitation')!.trigger('click')
    const dialog = w.get('dialog')
    const roles = dialog.findAll('[role="option"]').map(o => o.attributes('data-value'))
    expect(roles).toEqual(expect.arrayContaining(['author', 'space-admin']))
    expect(roles).not.toContain('admin')
    expect(dialog.text()).toContain('This space (Tech)')
  })

  it('offers a link or an email address, and nothing else', async () => {
    const w = await mountSurface(null)
    await button(w, 'New invitation')!.trigger('click')
    const delivery = w.get('dialog .tab-group').findAll('button').map(b => b.text())
    expect(delivery).toEqual(['Link', 'Email'])
  })

  it('links the identity hint to its input', async () => {
    const w = await mountSurface(null)
    await button(w, 'New invitation')!.trigger('click')
    await w.get('dialog').findAll('button').find(b => b.text() === 'Email')!.trigger('click')
    const input = w.get('dialog input[placeholder="user@example.com"]')
    const hint = input.attributes('aria-describedby')
    expect(hint).toBeTruthy()
    expect(w.get(`[id="${hint}"]`).text()).toBe('Must match exactly on registration')
  })

  it.each([500, 1200])('keeps create failures in the dialog at width %i', async surfaceWidth => {
    vi.mocked(createInvitation).mockRejectedValueOnce(new Error('Try again later'))
    const w = await mountSurface(null, surfaceWidth)
    await button(w, 'New invitation')!.trigger('click')
    // The teleported dialog is rendered again, so it is looked up after each step.
    const dialog = () => w.get('dialog')
    await dialog().findAll('button').find(b => b.text() === 'Create')!.trigger('click')
    await flushPromises()
    expect(dialog().text()).toContain('Try again later')
    expect(w.get('[data-testid="invitations-list"]').text()).not.toContain('Try again later')
    await dialog().findAll('button').find(b => b.text() === 'Dismiss')!.trigger('click')
    expect(dialog().text()).not.toContain('Try again later')
  })
})

describe('Invitation details panel', () => {
  it('keeps a failed create out of the details panel', async () => {
    withInstanceInvites()
    vi.mocked(createInvitation).mockRejectedValueOnce(new Error('Create broke'))
    const w = await mountSurface(null)
    await w.get('tr[data-row-key="site-link"] td').trigger('click')
    await button(w, 'New invitation')!.trigger('click')
    await w.get('dialog').findAll('button').find(b => b.text() === 'Create')!.trigger('click')
    await flushPromises()
    expect(w.get('dialog').text()).toContain('Create broke')
    await w.get('dialog').findAll('button').find(b => b.text() === 'Cancel')!.trigger('click')
    expect(w.get('[data-testid="invitation-panel"]').text()).not.toContain('Create broke')
  })

  it('shows a failed edit in the details panel', async () => {
    withInstanceInvites()
    vi.mocked(updateInvitation).mockRejectedValueOnce(new Error('Edit broke'))
    const w = await mountSurface(null)
    await w.get('tr[data-row-key="site-link"] td').trigger('click')
    const panel = () => w.get('[data-testid="invitation-panel"]')
    await panel().findAll('button').find(b => b.text() === 'Edit')!.trigger('click')
    await panel().findAll('button').find(b => b.text() === 'Save')!.trigger('click')
    await flushPromises()
    expect(panel().text()).toContain('Edit broke')
  })

  it('opens on a row click and says when an active invitation expires', async () => {
    withInstanceInvites()
    const w = await mountSurface(null)
    expect(w.find('[data-testid="invitation-panel"]').exists()).toBe(false)
    await w.get('tr[data-row-key="site-link"] td').trigger('click')
    const panel = w.get('[data-testid="invitation-panel"]')
    expect(panel.get('h2').text()).toBe('Invitation details')
    expect(panel.text()).toContain('Expires in 2 days')
    expect(panel.text()).toContain('Entire site')
  })

  it('says when an expired invitation expired', async () => {
    withInstanceInvites()
    const w = await mountSurface(null)
    await w.get('tr[data-row-key="expired-gone"] td').trigger('click')
    expect(w.get('[data-testid="invitation-panel"]').text()).toContain(`Expired on ${formatDate(expiredGone.expires_at, 'en')}`)
  })

  it('keeps used invitation details reachable in the narrow card layout', async () => {
    vi.mocked(listSpaceInvitations).mockResolvedValueOnce({ invitations: [{ ...techInvite, use_count: 1 }], counts: { active: 0, used: 1, expired: 0 } })
    const w = await mountSurface(techScope, 500)
    expect(w.find('table').exists()).toBe(false)
    expect(w.get('.data-card').text()).toContain('Tech')
    await button(w, 'Details')!.trigger('click')
    const panel = w.get('[data-testid="invitation-panel"]')
    expect(panel.get('h2').text()).toBe('Invitation details')
    expect(panel.text()).toContain('joiner')
    expect(w.get('[data-testid="invitations-list"]').attributes('style')).toContain('display: none')
  })

  it('keeps the table and opens details beside it on a 1006 px surface', async () => {
    withInstanceInvites()
    const w = await mountSurface(null, 1006)
    expect(w.find('table').exists()).toBe(true)
    await w.get('tr[data-row-key="email-tech"] td').trigger('click')
    expect(w.get('[data-testid="invitation-panel"]').get('h2').text()).toBe('Invitation details')
    expect(w.get('[data-testid="invitations-list"]').attributes('style') ?? '').not.toContain('display: none')
  })
})
