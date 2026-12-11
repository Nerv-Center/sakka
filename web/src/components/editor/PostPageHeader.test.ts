import { afterEach, expect, it } from 'vitest'
import { mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import PostPageHeader from './PostPageHeader.vue'
import type { SaveState } from '../../composables/visual-post/header-state'

const wrappers: VueWrapper[] = []
afterEach(() => { wrappers.splice(0).forEach(wrapper => wrapper.unmount()) })
function mountHeader(saveState: SaveState, overrides: { saveReason?: string; publishReason?: string; unavailable?: boolean; opensSignedOutDialog?: boolean } = {}) {
  const wrapper = mount(PostPageHeader, { props: { spaceName: 'Notes', saveState, primaryLabel: 'publish_now', ...overrides },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] }, attachTo: document.body })
  wrappers.push(wrapper)
  return wrapper
}
const named = (wrapper: VueWrapper, name: string) => wrapper.findAll('button').find(button => button.text() === name)

it('turns Save draft into Retry after a save with no response', async () => {
  const wrapper = mountHeader('not_saved')
  expect(wrapper.get('.save-status').text()).toBe('Not saved')
  expect(named(wrapper, 'Retry')).toBeUndefined()
  await named(wrapper, 'Save draft')!.trigger('click')
  expect(wrapper.emitted('save')).toHaveLength(1)

  await wrapper.setProps({ saveState: 'failed' })
  const status = wrapper.get('.save-status')
  expect(status.text()).toBe('Not saved: the server did not respond.')
  expect(status.attributes('role')).toBe('alert')
  expect(status.classes()).toContain('err')
  expect(named(wrapper, 'Save draft')).toBeUndefined()
  await named(wrapper, 'Retry')!.trigger('click')
  expect(wrapper.emitted('retry')).toHaveLength(1)
  expect(wrapper.emitted('save')).toHaveLength(1)
})

it.each([['signed_out', 'Signed out'], ['user_changed', 'Another user signed in']] as const)('on the post page shows %s as a short state that opens the signed-out dialog', async (state, text) => {
  const wrapper = mountHeader(state, { opensSignedOutDialog: true })
  expect(wrapper.find('.save-status').exists()).toBe(false)
  const chip = wrapper.get('button.signed-out-state')
  expect(chip.text()).toBe(text)
  expect(chip.attributes('aria-haspopup')).toBe('dialog')
  await chip.trigger('click')
  expect(wrapper.emitted('showSignedOut')).toHaveLength(1)
  expect(named(wrapper, 'Save draft')!.attributes('disabled')).toBeDefined()
  expect(wrapper.get('button.primary').attributes('disabled')).toBeDefined()
  await named(wrapper, 'Sign in')!.trigger('click')
  expect(wrapper.emitted('signIn')).toHaveLength(1)
})

it('disables saving and publishing while signed out and offers Sign in', async () => {
  const wrapper = mountHeader('signed_out')
  const status = wrapper.get('.save-status')
  expect(status.text()).toBe('You are signed out. Sign in again to save.')
  expect(status.attributes('role')).toBe('alert')
  expect(named(wrapper, 'Save draft')!.attributes('disabled')).toBeDefined()
  expect(wrapper.get('button.primary').attributes('disabled')).toBeDefined()
  expect(named(wrapper, 'Retry')).toBeUndefined()
  const signIn = named(wrapper, 'Sign in')!
  expect(signIn.attributes('disabled')).toBeUndefined()
  await signIn.trigger('click')
  expect(wrapper.emitted('signIn')).toHaveLength(1)
  await wrapper.get('button.primary').trigger('click')
  expect(wrapper.emitted('publish')).toBeUndefined()
})

it.each<[SaveState, string]>([['not_saved', 'Not saved'], ['saving', 'Saving'], ['saved', 'Saved'], ['none', '']])('shows %s as %j', (saveState, text) => {
  const wrapper = mountHeader(saveState)
  expect(wrapper.find('.save-status').exists() ? wrapper.get('.save-status').text() : '').toBe(text)
  expect(wrapper.find('.spinner').exists()).toBe(saveState === 'saving')
  expect(named(wrapper, 'Sign in')).toBeUndefined()
})

it('shows the space, the post status and the primary label', async () => {
  const wrapper = mountHeader('saved')
  expect(wrapper.get('.document-path').text()).toBe('Blog/Notes')
  await wrapper.setProps({ status: { state: 'draft', draftDiffers: false, liveChanged: false, scheduledFor: null, invalidPublishAt: null, draftSavedAt: 100, live: null } })
  expect(wrapper.get('.document-path').text()).toBe('Blog/NotesDraft')
  expect(wrapper.get('button.primary').text()).toBe('Publish now')
  await wrapper.setProps({ primaryLabel: 'publish_changes' })
  expect(wrapper.get('button.primary').text()).toBe('Publish changes')
  await wrapper.get('button.primary').trigger('click')
  expect(wrapper.emitted('publish')).toHaveLength(1)
})

it('keeps Save draft and Retry focusable but inert while a reason is set, and enables them when it clears', async () => {
  const wrapper = mountHeader('failed', { saveReason: 'Saving', publishReason: 'Saving' })
  const retry = named(wrapper, 'Retry')!
  expect(retry.attributes('aria-disabled')).toBe('true')
  expect(retry.attributes('disabled')).toBeUndefined()
  await retry.trigger('click')
  expect(wrapper.emitted('retry')).toBeUndefined()
  await wrapper.setProps({ saveState: 'saved', saveReason: '', publishReason: '' })
  expect(named(wrapper, 'Save draft')!.attributes('aria-disabled')).toBeUndefined()
  expect(wrapper.get('button.primary').attributes('aria-disabled')).toBeUndefined()
})

it.each([
  ['No changes since the last publish', 'publish_changes'],
  ['Wait for 1 upload to finish', 'publish_now'],
  ['Saving', 'publish_now'],
  ['Wait for the current change to finish', 'publish_now'],
] as const)('shows %j as a tooltip on the publish button and does not publish', async (reason, primaryLabel) => {
  const wrapper = mountHeader('saved', { publishReason: reason })
  await wrapper.setProps({ primaryLabel })
  const primary = wrapper.get('button.primary')
  expect(primary.attributes('aria-disabled')).toBe('true')
  expect(primary.attributes('disabled')).toBeUndefined()
  await primary.trigger('focus')
  const tooltip = document.body.querySelector('[role="tooltip"]')
  expect(tooltip?.textContent).toBe(reason)
  expect(primary.attributes('aria-describedby')).toBe(tooltip!.id)
  await primary.trigger('click')
  expect(wrapper.emitted('publish')).toBeUndefined()
  await primary.trigger('blur')
  expect(document.body.querySelector('[role="tooltip"]')).toBeNull()
  expect(primary.attributes('aria-describedby')).toBeUndefined()
})

it('shows the save reason as a tooltip on Save draft and does not save', async () => {
  const wrapper = mountHeader('saving', { saveReason: 'Saving' })
  const save = named(wrapper, 'Save draft')!
  await save.trigger('focus')
  expect(document.body.querySelector('[role="tooltip"]')?.textContent).toBe('Saving')
  await save.trigger('click')
  expect(wrapper.emitted('save')).toBeUndefined()
})

it('turns both buttons off with no tooltip while no draft has loaded', async () => {
  const wrapper = mountHeader('none', { unavailable: true, saveReason: 'Saving', publishReason: 'Saving' })
  for (const button of [named(wrapper, 'Save draft')!, wrapper.get('button.primary')]) {
    expect(button.attributes('disabled')).toBeDefined()
    expect(button.attributes('aria-disabled')).toBeUndefined()
    await button.trigger('focus')
  }
  expect(document.body.querySelector('[role="tooltip"]')).toBeNull()
})

it('keeps native disabled and no tooltip while signed out, whatever reason is passed', async () => {
  const wrapper = mountHeader('signed_out', { saveReason: 'Saving', publishReason: 'Saving' })
  for (const button of [named(wrapper, 'Save draft')!, wrapper.get('button.primary')]) {
    expect(button.attributes('disabled')).toBeDefined()
    expect(button.attributes('aria-disabled')).toBeUndefined()
    await button.trigger('focus')
  }
  expect(document.body.querySelector('[role="tooltip"]')).toBeNull()
})

it('keeps keyboard focus on Save draft when it turns into Retry', async () => {
  const wrapper = mount(PostPageHeader, { props: { spaceName: 'Notes', saveState: 'saving', primaryLabel: 'publish_now' },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] }, attachTo: document.body })
  wrappers.push(wrapper)
  const button = named(wrapper, 'Save draft')!.element as HTMLButtonElement
  button.focus()
  await wrapper.setProps({ saveState: 'failed' })
  expect(named(wrapper, 'Retry')!.element).toBe(button)
  expect(document.activeElement).toBe(button)
  await wrapper.setProps({ saveState: 'saved' })
  expect(named(wrapper, 'Save draft')!.element).toBe(button)
})

it('passes the status pill actions on', async () => {
  const wrapper = mountHeader('saved')
  await wrapper.setProps({ status: { state: 'published', draftDiffers: true, liveChanged: false, scheduledFor: null, invalidPublishAt: null, draftSavedAt: 100, live: { version: 1, publishedAt: 100, publishedBy: null } } })
  const pill = wrapper.findComponent({ name: 'PostStatusPill' })
  pill.vm.$emit('view'); pill.vm.$emit('discard'); pill.vm.$emit('publish')
  expect([wrapper.emitted('viewChanges')?.length, wrapper.emitted('discardChanges')?.length, wrapper.emitted('publish')?.length]).toEqual([1, 1, 1])
})
