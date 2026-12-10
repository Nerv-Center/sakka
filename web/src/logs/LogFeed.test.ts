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
  searchText: '',
}

describe('LogFeed', () => {
  it('renders a row per entry with actor and summary', () => {
    const w = mount(LogFeed, { props: { entries: [entry] } })
    expect(w.text()).toContain('203.0.113.5')
    expect(w.text()).toContain('Blocked: tor')
  })
  it('hides detail until the row is expanded, then shows the typed fields', async () => {
    const w = mount(LogFeed, { props: { entries: [entry] } })
    expect(w.text()).not.toContain('92')
    await w.find('[data-row-key]').trigger('click')
    expect(w.text()).toContain('Score'); expect(w.text()).toContain('92')
  })
  it('renders a mono field in the code font', async () => {
    const hash = '91bd6a6b16e947439f5b234e227db20557a6ca39d6d43f657d58cf9dc6ff8d9b'
    const w = mount(LogFeed, { props: { entries: [{ ...entry, detail: [{ label: 'Token hash', value: hash, mono: true }] }] } })
    await w.find('[data-row-key]').trigger('click')
    const value = w.get('[data-testid="log-detail"] dd')
    expect(value.text()).toBe(hash)
    expect(value.classes()).toEqual(expect.arrayContaining(['font-mono', 'break-all']))
    expect(w.get('[data-testid="log-detail"] dt').text()).toBe('Token hash')
  })
  it('emits action with the entry when an action button is clicked', async () => {
    const w = mount(LogFeed, { props: { entries: [entry] } })
    await w.find('[data-row-key]').trigger('click')
    await w.find('[data-testid="log-action"]').trigger('click')
    expect(w.emitted('action')![0]).toEqual([{ action: entry.actions[0], entry }])
  })
  it('renders an empty state when there are no entries', () => {
    const w = mount(LogFeed, { props: { entries: [] } })
    expect(w.find('[data-testid="log-empty"]').exists()).toBe(true)
  })
  it('shows the date and time of a recent entry, not a relative age', () => {
    const at = Date.now() - 5 * 60_000
    const w = mount(LogFeed, { props: { entries: [{ ...entry, at }] } })
    expect(w.get('time').text()).toBe(formatDateTime(at / 1000, 'en'))
    expect(w.text()).not.toContain('ago')
    expect(w.get('time').attributes('title')).toBeUndefined()
  })
  it('shows the date and time of an entry older than a week', () => {
    const at = Date.now() - 10 * 86_400_000
    const w = mount(LogFeed, { props: { entries: [{ ...entry, at }] } })
    expect(w.get('time').text()).toBe(formatDateTime(at / 1000, 'en'))
  })
})

describe('LogFeed table layout', () => {
  it('labels the shared table columns and exposes severity as text', () => {
    const w = mount(LogFeed, { props: { entries: [entry] } })
    expect(w.findAll('thead th').map(cell => cell.text())).toEqual([
      'Time', 'Severity', 'Category', 'User / source', 'Message',
    ])
    expect(w.get('tbody').text()).toContain('Error')
  })
})

describe('LogFeed sorting and expansion', () => {
  it('keeps details on their entry when sort order changes', async () => {
    const older = { ...entry, id: 'firewall:8', at: entry.at - 60000, summary: 'Older entry' }
    const w = mount(LogFeed, { props: { entries: [older, entry] } })
    expect(w.findAll('[data-row-key]')[0]!.attributes('data-row-key')).toBe(entry.id)
    await w.get('[data-row-key="firewall:9"] button').trigger('click')
    expect(w.get('[data-row-key="firewall:9"] + tr').text()).toContain('92')
    await w.get('thead th button').trigger('click') // desc -> original input order
    await w.get('thead th button').trigger('click') // ascending
    expect(w.findAll('[data-row-key]')[0]!.attributes('data-row-key')).toBe(older.id)
    expect(w.get('[data-row-key="firewall:9"] + tr').text()).toContain('92')
    expect(w.get('[data-row-key="firewall:8"]').attributes('aria-expanded')).toBe('false')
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
    const w = mount(LogFeed, { props: { entries: [long] } })
    const message = w.get('[data-testid="log-message"]')
    expect(message.classes()).toContain('truncate')
    expect(message.classes()).not.toContain('break-words')
    expect(message.attributes('title')).toBe(long.summary)
  })

  it('keeps the user on one line with the whole name in its title', () => {
    const w = mount(LogFeed, { props: { entries: [long] } })
    const actor = w.get('[data-testid="log-actor"]')
    expect(actor.classes()).toContain('truncate')
    expect(actor.attributes('title')).toBe('@a_really_long_username_for_layout_testing')
  })
})
