import { afterEach, expect, it } from 'vitest'
import { mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import PostPageHeader from './PostPageHeader.vue'
import type { SaveState } from '../../composables/visual-post/header-state'

const wrappers: VueWrapper[] = []
afterEach(() => { wrappers.splice(0).forEach(wrapper => wrapper.unmount()) })
function mountHeader(saveState: SaveState, overrides: { blocked?: boolean; primaryDisabled?: boolean; opensSignedOutDialog?: boolean } = {}) {
  const wrapper = mount(PostPageHeader, { props: { spaceName: 'Notes', saveState, primaryLabel: 'publish_now', primaryDisabled: false, blocked: false, ...overrides },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] } })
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

it('disables Save draft and Retry while another request runs, and the primary button when told to', async () => {
  const wrapper = mountHeader('failed', { blocked: true, primaryDisabled: true })
  expect(named(wrapper, 'Retry')!.attributes('disabled')).toBeDefined()
  expect(wrapper.get('button.primary').attributes('disabled')).toBeDefined()
  await wrapper.setProps({ saveState: 'saved', blocked: false, primaryDisabled: false })
  expect(named(wrapper, 'Save draft')!.attributes('disabled')).toBeUndefined()
  expect(wrapper.get('button.primary').attributes('disabled')).toBeUndefined()
})

it('keeps keyboard focus on Save draft when it turns into Retry', async () => {
  const wrapper = mount(PostPageHeader, { props: { spaceName: 'Notes', saveState: 'saving', primaryLabel: 'publish_now', primaryDisabled: false, blocked: false },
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
