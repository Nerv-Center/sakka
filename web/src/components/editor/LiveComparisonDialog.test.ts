import { afterEach, expect, it } from 'vitest'
import { mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { LiveComparison } from '../../api/generated'
import LiveComparisonDialog from './LiveComparisonDialog.vue'
import SourceDiff from './SourceDiff.vue'

const wrappers: VueWrapper[] = []
afterEach(() => { wrappers.splice(0).forEach(wrapper => wrapper.unmount()); document.body.innerHTML = '' })
const comparison: LiveComparison = { liveSource: 'The east wing\nholds fifty-eight.', draftSource: 'The east wing\nholds sixty-two.', liveVersion: 3, liveChanged: false, baseSource: null, baseVersion: null }
function mountDialog(mode: 'draft' | 'outside', value = comparison, busy = false) {
  const wrapper = mount(LiveComparisonDialog, { props: { comparison: value, mode, busy }, attachTo: document.body,
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] } })
  wrappers.push(wrapper)
  return wrapper
}
const buttons = (wrapper: VueWrapper) => wrapper.findAll('.modal-actions button')

it('draft mode offers Discard changes and Publish changes', async () => {
  const wrapper = mountDialog('draft')
  expect(wrapper.get('h2').text()).toBe('Draft compared with the live post')
  expect(wrapper.get('.close-button').attributes('aria-label')).toBe('Close draft compared with the live post')
  expect(buttons(wrapper).map(button => button.text())).toEqual(['Cancel', 'Discard changes', 'Publish changes'])
  const diff = wrapper.getComponent(SourceDiff)
  expect(diff.props()).toMatchObject({ before: comparison.liveSource, after: comparison.draftSource, layout: 'columns', beforeLabel: 'Published now', afterLabel: 'Your draft' })
  expect(wrapper.findAll('.diff-column h4').map(heading => heading.text())).toEqual(['Published now', 'Your draft'])
  await buttons(wrapper)[0]!.trigger('click')
  await buttons(wrapper)[1]!.trigger('click')
  await buttons(wrapper)[2]!.trigger('click')
  expect([wrapper.emitted('close'), wrapper.emitted('discard'), wrapper.emitted('publish')].map(events => events?.length)).toEqual([1, 1, 1])
})

it('outside mode offers Use the published version and Publish my draft', async () => {
  const wrapper = mountDialog('outside')
  expect(wrapper.get('h2').text()).toBe('Changes to the published post')
  expect(buttons(wrapper).map(button => button.text())).toEqual(['Cancel', 'Use the published version', 'Publish my draft'])
  await buttons(wrapper)[1]!.trigger('click')
  await buttons(wrapper)[2]!.trigger('click')
  expect([wrapper.emitted('discard')?.length, wrapper.emitted('publish')?.length]).toEqual([1, 1])
})

it('compares an empty published side when nothing is live, and disables the actions while busy', () => {
  const wrapper = mountDialog('draft', { ...comparison, liveSource: null }, true)
  expect(wrapper.getComponent(SourceDiff).props('before')).toBe('')
  expect(buttons(wrapper).map(button => button.attributes('disabled') !== undefined)).toEqual([false, true, true])
})
