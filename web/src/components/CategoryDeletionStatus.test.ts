import { afterEach, describe, expect, it } from 'vitest'
import { enableAutoUnmount, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import messages from '@/i18n/messages'
import type { CategoryDeletion } from '@/api/generated'
import CategoryDeletionStatus from './CategoryDeletionStatus.vue'

enableAutoUnmount(afterEach)

const deletion = (fields: Partial<CategoryDeletion> = {}): CategoryDeletion => ({
  id: 1, space: 'notes', category: 'travel', state: 'running', phase: 'posts', acting_name: 'Mira', started_at: 0,
  moved_to_general: 19500, moved_to_target: 0, remaining: 28713, ...fields,
})

function render(value: CategoryDeletion, busy = false) {
  return mount(CategoryDeletionStatus, {
    props: { deletion: value, busy },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en: messages } })] },
  })
}

const button = (wrapper: ReturnType<typeof render>, label: string) => wrapper.findAll('button').find(b => b.text() === label)
const bar = (wrapper: ReturnType<typeof render>) => wrapper.get('[data-testid="deletion-bar"]')

describe('CategoryDeletionStatus', () => {
  it('shows progress and Stop while running', async () => {
    const wrapper = render(deletion())
    expect(wrapper.text()).toContain('Deleting: 19,500 of 48,213 posts moved')
    expect(bar(wrapper).attributes('style')).toContain('width: 40.4%')
    expect(wrapper.find('.i-carbon-renew.animate-spin').exists()).toBe(true)
    await button(wrapper, 'Stop')!.trigger('click')
    expect(wrapper.emitted('stop')).toHaveLength(1)
    expect(button(wrapper, 'Resume delete')).toBeUndefined()
  })

  it('names the bar as a progress bar with its counts', () => {
    const track = render(deletion()).get('[role="progressbar"]')
    expect(track.attributes('aria-valuemin')).toBe('0')
    expect(track.attributes('aria-valuemax')).toBe('48213')
    expect(track.attributes('aria-valuenow')).toBe('19500')
    expect(track.attributes('aria-valuetext')).toBe('Deleting: 19,500 of 48,213 posts moved')
  })

  it('uses the singular for a one-post delete', () => {
    expect(render(deletion({ moved_to_general: 0, remaining: 1 })).text()).toContain('Deleting: 0 of 1 post moved')
    expect(render(deletion({ state: 'stopped', stop_reason: 'stopped_by', moved_to_general: 0, remaining: 1 })).text())
      .toContain('Delete stopped: 0 of 1 post moved')
  })

  it.each([
    ['stopped_by', 'Ana', 'Stopped by Ana.'],
    ['lost_access', 'Ana', 'Ana can no longer edit this space.'],
    ['publishing', null, 'A post in this category was being published for 5 minutes.'],
    ['address_in_use', 'hello', 'Post “hello” already exists in the category it would move to.'],
    ['cross_space', 'hello', 'Post “hello” cannot move to another space.'],
    ['unmatched_file', 'hello', 'Move or remove “hello.typ” before deleting this category.'],
    ['not_a_post', null, 'Move non-post files out of the category before deleting it.'],
    ['target_missing', 'archive', 'The category “archive” no longer exists.'],
    ['server_error', null, 'The server could not move a post. Check the server log.'],
  ])('shows the reason and both actions when stopped: %s', async (stop_reason, stop_detail, text) => {
    const wrapper = render(deletion({ state: 'stopped', stop_reason, stop_detail }))
    expect(wrapper.text()).toContain('Delete stopped: 19,500 of 48,213 posts moved')
    expect(wrapper.text()).toContain(text)
    expect(wrapper.find('.i-carbon-renew').exists()).toBe(false)
    expect(button(wrapper, 'Stop')).toBeUndefined()
    await button(wrapper, 'Keep category')!.trigger('click')
    await button(wrapper, 'Resume delete')!.trigger('click')
    expect(wrapper.emitted('keep')).toHaveLength(1)
    expect(wrapper.emitted('resume')).toHaveLength(1)
  })

  it('disables its buttons while an action is being sent', () => {
    const wrapper = render(deletion({ state: 'stopped', stop_reason: 'server_error' }), true)
    expect(wrapper.findAll('button').map(b => b.attributes('disabled'))).toEqual(['', ''])
  })

  it('shows finishing up in the records phase', () => {
    const wrapper = render(deletion({ phase: 'records', moved_to_general: 48213, remaining: 0 }))
    expect(wrapper.text()).toContain('Deleting: finishing up')
    expect(bar(wrapper).attributes('style')).toContain('width: 100%')
  })

  it('shows the wait text while a post is publishing', () => {
    const wrapper = render(deletion({ waiting_since: 100 }))
    expect(wrapper.text()).toContain('Waiting for a post that is being published')
    expect(wrapper.find('.i-carbon-renew').exists()).toBe(false)
    expect(button(wrapper, 'Stop')).toBeDefined()
  })
})
