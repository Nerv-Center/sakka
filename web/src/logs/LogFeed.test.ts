import { mount, config } from '@vue/test-utils'
import { describe, it, expect } from 'vitest'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]
import LogFeed from './LogFeed.vue'
import type { LogEntry } from './logEntry'
import { formatDateTime } from '@/utils/time-format'

const entry: LogEntry = {
  id: 'firewall:9', at: Date.now(), category: 'firewall', severity: 'error',
  actor: '203.0.113.5', summary: 'Blocked: tor, 47 hits',
  detail: [{ label: 'Score', value: '92' }, { label: 'Country', value: 'DE' }],
  actions: [{ type: 'move-to-allowlist', ip: '203.0.113.5' }],
}

describe('LogFeed', () => {
  it('renders a row per entry with actor and summary', () => {
    const w = mount(LogFeed, { props: { order: 'desc', entries: [entry] } })
    expect(w.text()).toContain('203.0.113.5')
    expect(w.text()).toContain('Blocked: tor')
  })
  it('hides detail until the row is expanded, then shows the typed fields', async () => {
    const w = mount(LogFeed, { props: { order: 'desc', entries: [entry] } })
    expect(w.text()).not.toContain('92')
    await w.find('[data-row-key]').trigger('click')
    expect(w.text()).toContain('Score'); expect(w.text()).toContain('92')
  })
  it('renders a mono field in the code font', async () => {
    const hash = '91bd6a6b16e947439f5b234e227db20557a6ca39d6d43f657d58cf9dc6ff8d9b'
    const w = mount(LogFeed, { props: { order: 'desc', entries: [{ ...entry, detail: [{ label: 'Token hash', value: hash, mono: true }] }] } })
    await w.find('[data-row-key]').trigger('click')
    const value = w.get('[data-testid="log-detail"] dd')
    expect(value.text()).toBe(hash)
    expect(value.classes()).toEqual(expect.arrayContaining(['font-mono', 'break-all']))
    expect(w.get('[data-testid="log-detail"] dt').text()).toBe('Token hash')
  })
  it('emits action with the entry when an action button is clicked', async () => {
    const w = mount(LogFeed, { props: { order: 'desc', entries: [entry] } })
    await w.find('[data-row-key]').trigger('click')
    await w.find('[data-testid="log-action"]').trigger('click')
    expect(w.emitted('action')![0]).toEqual([{ action: entry.actions[0], entry }])
  })
  it('renders an empty state when there are no entries', () => {
    const w = mount(LogFeed, { props: { order: 'desc', entries: [] } })
    expect(w.find('[data-testid="log-empty"]').exists()).toBe(true)
  })
  it('shows the date and time of a recent entry, not a relative age', () => {
    const at = Date.now() - 5 * 60_000
    const w = mount(LogFeed, { props: { order: 'desc', entries: [{ ...entry, at }] } })
    expect(w.get('time').text()).toBe(formatDateTime(at / 1000, 'en'))
    expect(w.text()).not.toContain('ago')
    expect(w.get('time').attributes('title')).toBeUndefined()
  })
  it('shows the date and time of an entry older than a week', () => {
    const at = Date.now() - 10 * 86_400_000
    const w = mount(LogFeed, { props: { order: 'desc', entries: [{ ...entry, at }] } })
    expect(w.get('time').text()).toBe(formatDateTime(at / 1000, 'en'))
  })
})

describe('LogFeed table layout', () => {
  it('labels the shared table columns and exposes severity as text', () => {
    const w = mount(LogFeed, { props: { order: 'desc', entries: [entry] } })
    expect(w.findAll('thead th').map(cell => cell.text())).toEqual([
      'Time', 'Severity', 'Category', 'User / source', 'Message',
    ])
    expect(w.get('tbody').text()).toContain('Error')
  })
})

describe('LogFeed sorting and expansion', () => {
  it('only makes Time sortable', () => {
    const wrapper = mount(LogFeed, { props: { entries: [entry], order: 'desc' } })
    expect(wrapper.findAll('thead button').map(button => button.text())).toEqual(['Time'])
  })

  it.each([['desc', 'asc'], ['asc', 'desc']] as const)('clicking Time switches order from %s to %s', async (order, next) => {
    const wrapper = mount(LogFeed, { props: { entries: [entry], order } })
    await wrapper.get('thead button').trigger('click')
    expect(wrapper.emitted('update:order')).toEqual([[next]])
  })

  it('preserves server order and keeps details on their entry when new rows arrive', async () => {
    const older = { ...entry, id: 'firewall:8', at: entry.at - 60000, summary: 'Older entry' }
    const wrapper = mount(LogFeed, { props: { entries: [older, entry], order: 'desc' } })
    expect(wrapper.get('[data-row-key]').attributes('data-row-key')).toBe(older.id)
    await wrapper.get('[data-row-key="firewall:9"] button').trigger('click')
    await wrapper.setProps({ entries: [entry, older], order: 'asc' })
    expect(wrapper.get('[data-row-key]').attributes('data-row-key')).toBe(entry.id)
    expect(wrapper.get('[data-row-key="firewall:9"] + tr').text()).toContain('92')
  })

  it('uses the supplied empty text', () => {
    const emptyText = 'No log entries match the filters.'
    const wrapper = mount(LogFeed, { props: { entries: [], order: 'desc', emptyText } })
    expect(wrapper.get('[data-testid="log-empty"]').text()).toBe(emptyText)
  })
})

describe('LogFeed one-line cells', () => {
  const long = {
    ...entry,
    category: 'audit' as const,
    actor: '@a_really_long_username_for_layout_testing',
    summary: 'Created post where-to-find-the-best-yuzu-sellers-after-22-00-in-the-old-quarter',
  }

  it('keeps the message on one line with an ellipsis and the full text in its title', () => {
    const w = mount(LogFeed, { props: { order: 'desc', entries: [long] } })
    const message = w.get('[data-testid="log-message"]')
    expect(message.classes()).toContain('truncate')
    expect(message.classes()).not.toContain('break-words')
    expect(message.attributes('title')).toBe(long.summary)
  })

  it('keeps the user on one line with the whole name in its title', () => {
    const w = mount(LogFeed, { props: { order: 'desc', entries: [long] } })
    const actor = w.get('[data-testid="log-actor"]')
    expect(actor.classes()).toContain('truncate')
    expect(actor.attributes('title')).toBe('@a_really_long_username_for_layout_testing')
  })
})
