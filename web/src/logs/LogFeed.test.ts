import { mount, config } from '@vue/test-utils'
import { describe, it, expect } from 'vitest'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]
import LogFeed from './LogFeed.vue'
import type { LogEntry } from './logEntry'

const entry: LogEntry = {
  id: 'firewall:9', at: Date.now(), category: 'firewall', severity: 'error',
  actor: '203.0.113.5', summary: 'Blocked — tor · 47 hits',
  detail: [{ key: 'score', value: '92' }, { key: 'country', value: 'DE' }],
  actions: [{ type: 'move-to-allowlist', ip: '203.0.113.5' }],
}

describe('LogFeed', () => {
  it('renders a row per entry with actor and summary', () => {
    const w = mount(LogFeed, { props: { entries: [entry] } })
    expect(w.text()).toContain('203.0.113.5')
    expect(w.text()).toContain('Blocked — tor')
  })
  it('hides detail until the row is expanded, then shows the typed fields', async () => {
    const w = mount(LogFeed, { props: { entries: [entry] } })
    expect(w.text()).not.toContain('92')
    await w.find('[data-testid="log-row"]').trigger('click')
    expect(w.text()).toContain('score'); expect(w.text()).toContain('92')
  })
  it('emits action with the entry when an action button is clicked', async () => {
    const w = mount(LogFeed, { props: { entries: [entry] } })
    await w.find('[data-testid="log-row"]').trigger('click')
    await w.find('[data-testid="log-action"]').trigger('click')
    expect(w.emitted('action')![0]).toEqual([{ action: entry.actions[0], entry }])
  })
  it('renders an empty state when there are no entries', () => {
    const w = mount(LogFeed, { props: { entries: [] } })
    expect(w.find('[data-testid="log-empty"]').exists()).toBe(true)
  })
  it('localizes the relative timestamp', () => {
    const w = mount(LogFeed, { props: { entries: [{ ...entry, at: Date.now() - 5 * 60_000 }] } })
    expect(w.text()).toContain('5m ago')
  })
})
