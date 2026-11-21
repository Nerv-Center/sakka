import { afterEach, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import SourceDiff from './SourceDiff.vue'
import * as lineDiff from '../../utils/line-diff'

vi.mock('../../utils/line-diff', { spy: true })

const global = { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] }
const before = Array.from({ length: 20 }, (_, index) => `line ${index + 1}`)
const after = before.map((text, index) => index === 9 ? 'changed' : text)
const props = { before: before.join('\n'), after: after.join('\n') }

it('shows line numbers and markers in the unified layout', () => {
  const wrapper = mount(SourceDiff, { props: { ...props, layout: 'unified' }, global })
  const removed = wrapper.get('.diff-line.removed'), added = wrapper.get('.diff-line.added')
  expect(removed.findAll('.diff-number').map(item => item.text())).toEqual(['10', ''])
  expect(added.findAll('.diff-number').map(item => item.text())).toEqual(['', '10'])
  expect(removed.get('.diff-marker').text()).toBe('-')
  expect(added.get('.diff-marker').text()).toBe('+')
  expect(removed.text()).toContain('line 10')
  expect(added.text()).toContain('changed')
})

it('expands a fold when clicked', async () => {
  const wrapper = mount(SourceDiff, { props: { ...props, layout: 'unified' }, global })
  expect(wrapper.findAll('.diff-line')).toHaveLength(6)
  const fold = wrapper.findAll('button.diff-fold').find(item => item.text() === '8 unchanged lines')!
  await fold.trigger('click')
  expect(wrapper.findAll('.diff-line')).toHaveLength(14)
  expect(wrapper.findAll('button.diff-fold')).toHaveLength(1)
})

it('labels both columns', () => {
  const wrapper = mount(SourceDiff, { props: { ...props, layout: 'columns', beforeLabel: 'Published now', afterLabel: 'Your draft' }, global })
  expect(wrapper.findAll('h4').map(item => item.text())).toEqual(['Published now', 'Your draft'])
  expect(wrapper.find('.diff-cell.removed').text()).toContain('line 10')
  expect(wrapper.find('.diff-cell.added').text()).toContain('changed')
})

it.each(['unified', 'columns'] as const)('marks removed text as a deletion and added text as an insertion in the %s layout', layout => {
  const wrapper = mount(SourceDiff, { props: { ...props, layout }, global })
  expect(wrapper.findAll('del').map(item => item.text())).toEqual(['line 10'])
  expect(wrapper.findAll('ins').map(item => item.text())).toEqual(['changed'])
})

it.each([['unified', '.diff-line'], ['columns', '.diff-column:first-child .diff-cell']] as const)('draws the first 400 rows and more when the end scrolls into view (%s)', async (layout, row) => {
  const observers: { callback: IntersectionObserverCallback; targets: Element[] }[] = []
  vi.stubGlobal('IntersectionObserver', class {
    targets: Element[] = []
    constructor(callback: IntersectionObserverCallback) { observers.push({ callback, targets: this.targets }) }
    observe(target: Element) { this.targets.push(target) }
    unobserve() {} disconnect() {}
  })
  const lines = (word: string) => Array.from({ length: 1000 }, (_, index) => `${word} ${index + 1}`).join('\n')
  const wrapper = mount(SourceDiff, { props: { before: lines('old'), after: lines('new'), layout }, global, attachTo: document.body })
  await flushPromises()
  expect(wrapper.findAll(row)).toHaveLength(400)
  const observer = observers.at(-1)!
  observer.callback([{ isIntersecting: true, target: observer.targets[0]! } as unknown as IntersectionObserverEntry], {} as IntersectionObserver)
  await flushPromises()
  expect(wrapper.findAll(row)).toHaveLength(800)
  wrapper.unmount()
})
afterEach(() => vi.unstubAllGlobals())

it.each(['unified', 'columns'] as const)('limits the line comparison to 250 ms (%s)', layout => {
  vi.mocked(lineDiff.diffLines).mockClear()
  mount(SourceDiff, { props: { ...props, layout }, global }).unmount()
  expect(lineDiff.diffLines).toHaveBeenCalledWith(props.before, props.after, { timeoutMs: 250 })
})

/** IntersectionObserver stand-in; `scrollToEnd()` reports the newest observed element in view. */
function stubObserver() {
  const observers: { callback: IntersectionObserverCallback; targets: Element[] }[] = []
  vi.stubGlobal('IntersectionObserver', class {
    targets: Element[] = []
    constructor(callback: IntersectionObserverCallback) { observers.push({ callback, targets: this.targets }) }
    observe(target: Element) { this.targets.push(target) }
    unobserve() {} disconnect() {}
  })
  return async () => {
    const observer = observers.at(-1)!
    observer.callback([{ isIntersecting: true, target: observer.targets[0]! } as unknown as IntersectionObserverEntry], {} as IntersectionObserver)
    await flushPromises()
  }
}
const numbered = (word: string, count = 1000) => Array.from({ length: count }, (_, index) => `${word} ${index + 1}`)

it("an expanded fold's lines join the drawn rows", async () => {
  const scrollToEnd = stubObserver()
  const same = numbered('same'), changed = ['changed', ...same.slice(1)]
  const wrapper = mount(SourceDiff, { props: { before: same.join('\n'), after: changed.join('\n'), layout: 'unified' }, global, attachTo: document.body })
  await flushPromises()
  expect(wrapper.findAll('.diff-line')).toHaveLength(4)
  await wrapper.get('.diff-fold').trigger('click'); await flushPromises()
  expect(wrapper.findAll('.diff-line')).toHaveLength(400)
  expect(wrapper.find('.diff-fold').exists()).toBe(false)
  await scrollToEnd()
  expect(wrapper.findAll('.diff-line')).toHaveLength(800)
  wrapper.unmount()
})

it('the drawn rows reset when the texts change', async () => {
  const scrollToEnd = stubObserver()
  const wrapper = mount(SourceDiff, { props: { before: numbered('old').join('\n'), after: numbered('new').join('\n'), layout: 'unified' }, global, attachTo: document.body })
  await flushPromises()
  await scrollToEnd()
  expect(wrapper.findAll('.diff-line')).toHaveLength(800)
  await wrapper.setProps({ before: numbered('earlier').join('\n'), after: numbered('later').join('\n') }); await flushPromises()
  expect(wrapper.findAll('.diff-line')).toHaveLength(400)
  expect(wrapper.get('.diff-line').text()).toContain('earlier 1')
  wrapper.unmount()
})
