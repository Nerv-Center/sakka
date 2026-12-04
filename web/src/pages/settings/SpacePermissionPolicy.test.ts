import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { mount, flushPromises, config } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import SpacePermissionPolicy from './SpacePermissionPolicy.vue'
import { SAVED_DWELL_MS } from '@/composables/useSettingCommit'
import { getSpaceCustomizationPolicy, getSpaceInvitePolicy, setSpaceCustomizationPolicy, setSpaceInvitePolicy } from '@/api/client'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } })]
vi.mock('@/api/client', () => ({
  getSpaceCustomizationPolicy: vi.fn(), getSpaceInvitePolicy: vi.fn(),
  setSpaceCustomizationPolicy: vi.fn(), setSpaceInvitePolicy: vi.fn(),
  patchInstanceSettings: vi.fn(), patchUserSettings: vi.fn(), patchSpaceSettings: vi.fn(), lastRestartRequired: { value: [] },
}))
beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(getSpaceCustomizationPolicy).mockResolvedValue({ allow_space_admins: true })
  vi.mocked(getSpaceInvitePolicy).mockResolvedValue({ role_ceiling: 'editor' })
  vi.mocked(setSpaceCustomizationPolicy).mockResolvedValue({ allow_space_admins: false })
  vi.mocked(setSpaceInvitePolicy).mockResolvedValue({ role_ceiling: 'author' })
})
async function chooseRole(wrapper: ReturnType<typeof mount>, label: string) {
  await wrapper.get('[data-testid=role-ceiling-select] .select-trigger').trigger('click')
  const option = wrapper.findAll('[role=option]').find(item => item.text() === label)
  expect(option).toBeDefined()
  await option!.trigger('click')
  await flushPromises()
}

const customizationDescription = (w: ReturnType<typeof mount>) => w.get('[data-setting-id=allow-space-customization] [data-description]').text()
// The row's hidden spacer always holds the base description, whatever the visible line says.
const baseDescription = (w: ReturnType<typeof mount>, row: string) => w.get(`[data-setting-id=${row}] span.invisible[aria-hidden="true"]`).text()
const customizationBaseDescription = (w: ReturnType<typeof mount>) => baseDescription(w, 'allow-space-customization')
const ceilingBaseDescription = (w: ReturnType<typeof mount>) => baseDescription(w, 'space-role-ceiling')
const ceilingDescription = (w: ReturnType<typeof mount>) => w.get('[data-setting-id=space-role-ceiling] [data-description]').text()

describe('instance-owned space permissions', () => {
  it('loads the selected space and saves customization independently of the role ceiling', async () => {
    const wrapper = mount(SpacePermissionPolicy, { props: { space: 'alpha' } })
    expect(wrapper.find('[role="switch"]').exists()).toBe(false)
    await flushPromises()
    expect(getSpaceCustomizationPolicy).toHaveBeenCalledWith('alpha')
    await wrapper.get('[role="switch"]').trigger('click')
    await flushPromises()
    expect(setSpaceCustomizationPolicy).toHaveBeenCalledWith('alpha', { allow_space_admins: false })
    expect(setSpaceInvitePolicy).not.toHaveBeenCalled()
    await chooseRole(wrapper, 'Author')
    await flushPromises()
    expect(setSpaceInvitePolicy).toHaveBeenCalledWith('alpha', { role_ceiling: 'author' })
  })
  it('rolls back a rejected policy toggle and retries its intended value', async () => {
    vi.mocked(setSpaceCustomizationPolicy).mockRejectedValueOnce(new Error('Unavailable'))
    const wrapper = mount(SpacePermissionPolicy, { props: { space: 'alpha' } })
    await flushPromises()
    await wrapper.get('[role="switch"]').trigger('click')
    await flushPromises()
    expect(wrapper.get('[role="switch"]').attributes('aria-checked')).toBe('true')
    expect(wrapper.text()).toContain('Unavailable')
    await wrapper.get('[data-action="retry"]').trigger('click')
    await flushPromises()
    expect(setSpaceCustomizationPolicy).toHaveBeenLastCalledWith('alpha', { allow_space_admins: false })
    expect(wrapper.get('[role="switch"]').attributes('aria-checked')).toBe('false')
  })
  it('does not show editable policy controls on a failed load', async () => {
    vi.mocked(getSpaceCustomizationPolicy).mockRejectedValueOnce(new Error('Forbidden'))
    const wrapper = mount(SpacePermissionPolicy, { props: { space: 'alpha' } })
    await flushPromises()
    expect(wrapper.find('[role="switch"]').exists()).toBe(false)
    expect(wrapper.text()).toContain('Forbidden')
  })
})

it.each(['customization', 'invitations'])('keeps the other delegation control usable when %s fails', async (failed) => {
  if (failed === 'customization') vi.mocked(getSpaceCustomizationPolicy).mockRejectedValueOnce(new Error('Customization unavailable'))
  else vi.mocked(getSpaceInvitePolicy).mockRejectedValueOnce(new Error('Invitations unavailable'))
  const wrapper = mount(SpacePermissionPolicy, { props: { space: 'alpha' } })
  await flushPromises()
  expect(wrapper.find('[role="switch"]').exists()).toBe(failed !== 'customization')
  expect(wrapper.find('[data-testid=role-ceiling-select]').exists()).toBe(failed !== 'invitations')
})

describe('space role explanations and limits', () => {
  it('shows all four real space roles and their current capabilities', async () => {
    const w = mount(SpacePermissionPolicy, { props: { space: 'alpha' } })
    await flushPromises()
    expect(w.findAll('[data-testid=space-role-guide] dt').map(r => r.text())).toEqual(['Reader', 'Author', 'Editor', 'Space admin'])
    expect(w.findAll('[data-testid=space-role-guide] dd').map(r => r.text())).toEqual([
      'Read content available to space members.',
      'Create posts and manage their own posts.',
      'Same writing permissions as Author.',
      'Manage members and space settings.',
    ])
    expect(ceilingDescription(w)).toBe('Can assign: Reader, Author, Editor.')
  })

  it('restores the role limit and available-role summary on failure, then retries', async () => {
    vi.mocked(setSpaceInvitePolicy).mockRejectedValueOnce(new Error('Role policy unavailable'))
    const w = mount(SpacePermissionPolicy, { props: { space: 'alpha' } })
    await flushPromises()
    await chooseRole(w, 'Author')
    await flushPromises()
    expect(w.get('[data-testid=role-ceiling-select] .select-trigger').text()).toBe('Editor')
    expect(w.text()).toContain('Role policy unavailable')
    expect(ceilingBaseDescription(w)).toBe('Can assign: Reader, Author, Editor.')
    await w.get('[data-action=retry]').trigger('click')
    await flushPromises()
    expect(setSpaceInvitePolicy).toHaveBeenLastCalledWith('alpha', { role_ceiling: 'author' })
    expect(ceilingBaseDescription(w)).toBe('Can assign: Reader, Author.')
    await w.get('[data-action=undo]').trigger('click')
    await flushPromises()
    expect(setSpaceInvitePolicy).toHaveBeenLastCalledWith('alpha', { role_ceiling: 'editor' })
  })

  it('does not silently replace an unsupported server role with a valid choice', async () => {
    vi.mocked(getSpaceInvitePolicy).mockResolvedValueOnce({ role_ceiling: 'owner' })
    const w = mount(SpacePermissionPolicy, { props: { space: 'alpha' } })
    await flushPromises()
    expect(w.find('[data-testid=role-ceiling-select]').exists()).toBe(false)
    expect(w.text()).toContain('unsupported role')
    expect(w.find('[role=switch]').exists()).toBe(true)
    expect(setSpaceInvitePolicy).not.toHaveBeenCalled()
  })

  it('explains customization separately and retains site-admin control when delegation is off', async () => {
    vi.mocked(getSpaceCustomizationPolicy).mockResolvedValueOnce({ allow_space_admins: false })
    const w = mount(SpacePermissionPolicy, { props: { space: 'alpha' } })
    await flushPromises()
    expect(customizationDescription(w)).toBe('Only site admins can customize.')
    expect(w.get('[role=switch]').attributes('aria-checked')).toBe('false')
  })
})

it('ends every load error with what to do and separates several with a full stop', async () => {
  vi.mocked(getSpaceCustomizationPolicy).mockRejectedValueOnce(new Error(''))
  vi.mocked(getSpaceInvitePolicy).mockRejectedValueOnce(new Error(''))
  const w = mount(SpacePermissionPolicy, { props: { space: 'alpha' } })
  await flushPromises()
  const text = w.get('[role=alert]').text()
  expect(text).toBe('Could not load space permissions. Reload the page to try again. Could not load space permissions. Reload the page to try again.')
  expect(text).not.toContain('·')
})

describe('permission status in the row descriptions', () => {
  afterEach(() => vi.useRealTimers())

  it('switches the customization description with the toggle', async () => {
    const w = mount(SpacePermissionPolicy, { props: { space: 'alpha' } })
    await flushPromises()
    expect(customizationDescription(w)).toBe('Space admins can customize.')
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    await w.get('[role="switch"]').trigger('click')
    await flushPromises()
    await vi.advanceTimersByTimeAsync(SAVED_DWELL_MS + 1)
    expect(customizationDescription(w)).toBe('Only site admins can customize.')
    await w.get('[role="switch"]').trigger('click')
    await flushPromises()
    await vi.advanceTimersByTimeAsync(SAVED_DWELL_MS + 1)
    expect(customizationDescription(w)).toBe('Space admins can customize.')
  })

  it('keeps the customization description on the saved state when a write fails, then follows the retry', async () => {
    vi.mocked(setSpaceCustomizationPolicy).mockRejectedValueOnce(new Error('Unavailable'))
    const w = mount(SpacePermissionPolicy, { props: { space: 'alpha' } })
    await flushPromises()
    await w.get('[role="switch"]').trigger('click')
    await flushPromises()
    expect(w.text()).toContain('Unavailable')
    expect(customizationBaseDescription(w)).toBe('Space admins can customize.')
    await w.get('[data-action="retry"]').trigger('click')
    await flushPromises()
    expect(customizationBaseDescription(w)).toBe('Only site admins can customize.')
  })

  it('lists the roles up to the chosen limit in the role limit description', async () => {
    const w = mount(SpacePermissionPolicy, { props: { space: 'alpha' } })
    await flushPromises()
    expect(ceilingDescription(w)).toBe('Can assign: Reader, Author, Editor.')
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    await chooseRole(w, 'Author')
    await vi.advanceTimersByTimeAsync(SAVED_DWELL_MS + 1)
    expect(ceilingDescription(w)).toBe('Can assign: Reader, Author.')
  })

  it('has no footnotes and no status text beside the toggle', async () => {
    const w = mount(SpacePermissionPolicy, { props: { space: 'alpha' } })
    await flushPromises()
    expect(w.find('.policy-footnote').exists()).toBe(false)
    expect(w.find('.policy-status').exists()).toBe(false)
    expect(w.text()).not.toContain('stay unchanged')
    expect(w.text()).not.toContain('keeps the current appearance')
  })
})
