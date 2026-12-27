import { afterEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'

vi.mock('@/api/client', () => ({
  listSpaces: vi.fn(async () => [{ slug: 'example', name: 'Example', space_type: 'blog' }]),
  getThemeAssignments: vi.fn(async () => [['default', 'vanilla-base']]),
  getSettings: vi.fn(async () => ({ config: { default_theme: 'editorial', homepage_theme: 'editorial' } })),
  setThemeAssignment: vi.fn(),
  deleteThemeAssignment: vi.fn(),
}))

import BaseModal from '@/components/ui/BaseModal.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import { deferred } from '@/composables/visual-post/test-fixtures'
import AssignThemeModal from './AssignThemeModal.vue'
import { deleteThemeAssignment, listSpaces, setThemeAssignment } from '@/api/client'

enableAutoUnmount(afterEach)
afterEach(() => vi.clearAllMocks())

type Saved = Awaited<ReturnType<typeof setThemeAssignment>>
async function render(handlers: { onChanged?: () => void; onClose?: () => void } = {}) {
  const wrapper = mount(AssignThemeModal, {
    props: { theme: 'harbour', ...handlers },
    global: {
      plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
      stubs: { teleport: true },
    },
    attachTo: document.body,
  })
  await flushPromises()
  return wrapper
}

// The homepage theme is set in Settings, Appearance only; the homepage never
// reads an assignment, so the dialog doesn't offer one.
describe('AssignThemeModal', () => {
  it('offers no Homepage assignment', async () => {
    const wrapper = await render()
    const rows = wrapper.findAll('.assign-row').map(row => row.find('.text-sm').text())
    expect(rows).toEqual(['Login', 'Invitation', 'Example'])
    // A scope without its own row renders with the site default setting.
    expect(wrapper.text()).not.toContain('Unchecked items')
    expect(wrapper.findAll('.assign-current').map(c => c.text())).toEqual(['editorial', 'editorial', 'editorial'])
  })

  // The space bar on a checkbox reaches the page as a change event only.
  it('saves when a box changes', async () => {
    const wrapper = await render()
    const box = wrapper.findAll<HTMLInputElement>('input[type="checkbox"]')[2]!

    await box.setValue(true)
    await flushPromises()
    expect(setThemeAssignment).toHaveBeenCalledExactlyOnceWith('space.example', 'harbour')
    expect(wrapper.emitted('changed')).toHaveLength(1)
    expect(wrapper.findAll('.assign-current')[2]!.text()).toBe('harbour')

    await box.setValue(false)
    await flushPromises()
    expect(deleteThemeAssignment).toHaveBeenCalledExactlyOnceWith('space.example')
    expect(wrapper.findAll('.assign-current')[2]!.text()).toBe('editorial')
  })

  it('saves once for a click on the row and once for a click on the box', async () => {
    const wrapper = await render()
    await wrapper.findAll('.assign-row')[0]!.trigger('click')
    await flushPromises()
    expect(setThemeAssignment).toHaveBeenCalledExactlyOnceWith('login', 'harbour')
    await wrapper.findAll('input[type="checkbox"]')[1]!.trigger('click')
    await flushPromises()
    expect(vi.mocked(setThemeAssignment).mock.calls).toEqual([['login', 'harbour'], ['invitation', 'harbour']])
    expect(deleteThemeAssignment).not.toHaveBeenCalled()
  })

  it('records the theme it sent when the theme prop changes meanwhile', async () => {
    let finish!: () => void
    vi.mocked(setThemeAssignment).mockReturnValueOnce(new Promise<void>(resolve => { finish = resolve }) as never)
    const wrapper = await render()
    await wrapper.findAll<HTMLInputElement>('input[type="checkbox"]')[0]!.setValue(true)
    await wrapper.setProps({ theme: 'other' })
    finish()
    await flushPromises()
    expect(setThemeAssignment).toHaveBeenCalledExactlyOnceWith('login', 'harbour')
    expect(wrapper.findAll('.assign-current')[0]!.text()).toBe('harbour')
  })

  it('shows the saved state and the error when saving fails', async () => {
    vi.mocked(setThemeAssignment).mockRejectedValueOnce(new Error('disk full'))
    const wrapper = await render()
    const box = wrapper.findAll<HTMLInputElement>('input[type="checkbox"]')[0]!
    await box.setValue(true)
    await flushPromises()
    expect(setThemeAssignment).toHaveBeenCalledOnce()
    expect(box.element.checked).toBe(false)
    expect(wrapper.text()).toContain('disk full')
    expect(wrapper.emitted('changed')).toBeUndefined()
  })
})

const box = (wrapper: VueWrapper, row: number) => wrapper.findAll<HTMLInputElement>('input[type="checkbox"]')[row]!
const current = (wrapper: VueWrapper, row: number) => wrapper.findAll('.assign-current')[row]!.text()

describe('AssignThemeModal changes while a save runs', () => {
  it('sends the last choice of a row once its request is done', async () => {
    const first = deferred<Saved>()
    vi.mocked(setThemeAssignment).mockReturnValueOnce(first.promise)
    const second = deferred<Saved>()
    vi.mocked(deleteThemeAssignment).mockReturnValueOnce(second.promise)
    const wrapper = await render()

    await box(wrapper, 0).setValue(true)
    await box(wrapper, 0).setValue(false)
    expect(box(wrapper, 0).element.disabled).toBe(false)
    expect(deleteThemeAssignment).not.toHaveBeenCalled()

    first.resolve({ ok: true })
    await flushPromises()
    expect(deleteThemeAssignment).toHaveBeenCalledExactlyOnceWith('login')
    // The box keeps showing the choice, not the value saved in between.
    expect(box(wrapper, 0).element.checked).toBe(false)

    second.resolve({ ok: true })
    await flushPromises()
    expect(box(wrapper, 0).element.checked).toBe(false)
    expect(current(wrapper, 0)).toBe('editorial')
    expect(setThemeAssignment).toHaveBeenCalledOnce()
  })

  it('sends nothing more when the last choice is what was just saved', async () => {
    const first = deferred<Saved>()
    vi.mocked(setThemeAssignment).mockReturnValueOnce(first.promise)
    const wrapper = await render()
    for (const choice of [true, false, true]) await box(wrapper, 0).setValue(choice)
    first.resolve({ ok: true })
    await flushPromises()
    expect(setThemeAssignment).toHaveBeenCalledOnce()
    expect(deleteThemeAssignment).not.toHaveBeenCalled()
    expect(box(wrapper, 0).element.checked).toBe(true)
    expect(current(wrapper, 0)).toBe('harbour')
  })

  it('drops the waiting choice after a failure and shows what is saved', async () => {
    const first = deferred<Saved>()
    vi.mocked(setThemeAssignment).mockReturnValueOnce(first.promise)
    const wrapper = await render()
    for (const choice of [true, false, true]) await box(wrapper, 0).setValue(choice)
    first.reject(new Error('disk full'))
    await flushPromises()
    expect(setThemeAssignment).toHaveBeenCalledOnce()
    expect(deleteThemeAssignment).not.toHaveBeenCalled()
    expect(box(wrapper, 0).element.checked).toBe(false)
    expect(wrapper.get('[role="alert"]').text()).toContain('disk full')
  })

  it('keeps the error of one row when another row is saved', async () => {
    vi.mocked(setThemeAssignment).mockRejectedValueOnce(new Error('disk full'))
    const wrapper = await render()
    await box(wrapper, 0).setValue(true)
    await flushPromises()
    await box(wrapper, 1).setValue(true)
    await flushPromises()
    expect(wrapper.get('[role="alert"]').text()).toContain('disk full')
    await box(wrapper, 0).setValue(true)
    await flushPromises()
    expect(wrapper.find('[role="alert"]').exists()).toBe(false)
  })

  it('saves different rows at the same time', async () => {
    vi.mocked(setThemeAssignment).mockReturnValue(new Promise(() => {}))
    const wrapper = await render()
    await box(wrapper, 0).setValue(true)
    await box(wrapper, 1).setValue(true)
    expect(vi.mocked(setThemeAssignment).mock.calls.map(([scope]) => scope)).toEqual(['login', 'invitation'])
    vi.mocked(setThemeAssignment).mockReset()
  })
})

describe('AssignThemeModal closing', () => {
  const ways: [string, (wrapper: VueWrapper) => Promise<unknown>][] = [
    ['Done', w => w.findAll('button').find(b => b.text() === 'Done')!.trigger('click')],
    ['the close button', w => w.get('button[aria-label="Close"]').trigger('click')],
    // BaseModal's own tests check that both end in its close event.
    ['Escape or the backdrop', async w => { w.getComponent(BaseModal).vm.$emit('close') }],
  ]

  it.each(ways)('closes at once with %s when nothing is being saved', async (_, close) => {
    const onClose = vi.fn()
    const wrapper = await render({ onClose })
    await close(wrapper)
    expect(onClose).toHaveBeenCalledOnce()
  })

  it.each(ways)('waits for every running save with %s, then reports the change before it closes', async (_, close) => {
    const login = deferred<Saved>()
    const invitation = deferred<Saved>()
    vi.mocked(setThemeAssignment).mockReturnValueOnce(login.promise).mockReturnValueOnce(invitation.promise)
    const events: string[] = []
    const wrapper = await render({ onChanged: () => events.push('changed'), onClose: () => events.push('close') })
    await box(wrapper, 0).setValue(true)
    await box(wrapper, 1).setValue(true)
    await close(wrapper)
    expect(events).toEqual([])
    login.resolve({ ok: true })
    await flushPromises()
    expect(events).toEqual(['changed'])
    invitation.resolve({ ok: true })
    await flushPromises()
    expect(events).toEqual(['changed', 'changed', 'close'])
  })

  it('says that it is saving while it waits, and offers Done again after a failure', async () => {
    const login = deferred<Saved>()
    vi.mocked(setThemeAssignment).mockReturnValueOnce(login.promise)
    const wrapper = await render()
    // Looked up each time: the teleport stub replaces the buttons on every render.
    const done = () => wrapper.findAll('button').at(-1)!
    await box(wrapper, 0).setValue(true)
    expect(done().text()).toBe('Done')
    await done().trigger('click')
    expect(done().text()).toBe('Saving...')
    login.reject(new Error('disk full'))
    await flushPromises()
    expect(done().text()).toBe('Done')
  })

  it('stays open with the error when one of the saves fails', async () => {
    const login = deferred<Saved>()
    const invitation = deferred<Saved>()
    vi.mocked(setThemeAssignment).mockReturnValueOnce(login.promise).mockReturnValueOnce(invitation.promise)
    const onClose = vi.fn()
    const wrapper = await render({ onClose })
    await box(wrapper, 0).setValue(true)
    await box(wrapper, 1).setValue(true)
    await ways[0]![1](wrapper)
    login.reject(new Error('disk full'))
    await flushPromises()
    invitation.resolve({ ok: true })
    await flushPromises()
    expect(onClose).not.toHaveBeenCalled()
    expect(wrapper.get('[role="alert"]').text()).toContain('disk full')
    await ways[0]![1](wrapper)
    expect(onClose).toHaveBeenCalledOnce()
  })
})

describe('AssignThemeModal loading', () => {
  it('shows a placeholder instead of rows until the lists have loaded', async () => {
    const spaces = deferred<Awaited<ReturnType<typeof listSpaces>>>()
    vi.mocked(listSpaces).mockReturnValueOnce(spaces.promise)
    const wrapper = await render()
    expect(wrapper.findComponent(LoadingPlaceholder).exists()).toBe(true)
    expect(wrapper.findAll('.assign-row')).toHaveLength(0)
    expect(wrapper.text()).not.toContain('No spaces yet.')
    spaces.resolve([])
    await flushPromises()
    expect(wrapper.findComponent(LoadingPlaceholder).exists()).toBe(false)
    expect(wrapper.findAll('.assign-row')).toHaveLength(2)
    expect(wrapper.text()).toContain('No spaces yet.')
  })

  it('shows only the error when loading fails', async () => {
    vi.mocked(listSpaces).mockRejectedValueOnce(new Error('server unreachable'))
    const wrapper = await render()
    expect(wrapper.get('[role="alert"]').text()).toBe('server unreachable')
    expect(wrapper.findComponent(LoadingPlaceholder).exists()).toBe(false)
    expect(wrapper.findAll('.assign-row')).toHaveLength(0)
    expect(wrapper.text()).not.toContain('No spaces yet.')
  })
})
