import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import SettingsSearch from './SettingsSearch.vue'
import type { SettingsSearchEntry } from '@/settings/search-entry'

const index: SettingsSearchEntry[] = [
  { id: 'font-size', sectionId: 'editor', label: 'Font size', description: 'Editor text size', typeChip: '10–24 px' },
  { id: 'font-display', sectionId: 'appearance', label: 'Font display', typeChip: 'choice' },
  { id: 'editor-theme', sectionId: 'appearance', label: 'Editor theme', keywords: ['font', 'codemirror'], typeChip: 'choice' },
  { id: 'line-numbers', sectionId: 'editor', label: 'Line numbers', typeChip: 'on / off' },
]

describe('SettingsSearch', () => {
  it('shows no results dropdown when the query is empty', () => {
    const w = mount(SettingsSearch, { props: { index } })
    expect(w.find('[data-testid^="search-hit-"]').exists()).toBe(false)
  })

  it('filters by label match', async () => {
    const w = mount(SettingsSearch, { props: { index } })
    await w.find('[data-testid="settings-search-input"]').setValue('display')
    expect(w.find('[data-testid="search-hit-font-display"]').exists()).toBe(true)
    expect(w.find('[data-testid="search-hit-font-size"]').exists()).toBe(false)
  })

  it('filters by keyword match even when the label does not contain the query', async () => {
    const w = mount(SettingsSearch, { props: { index } })
    await w.find('[data-testid="settings-search-input"]').setValue('codemirror')
    expect(w.find('[data-testid="search-hit-editor-theme"]').exists()).toBe(true)
  })

  it('filters by section match even when the label, description, and keywords do not contain the query', async () => {
    // "appearance" only appears as the sectionId of font-display/editor-theme —
    // neither entry's label/description/keywords mention it.
    const w = mount(SettingsSearch, { props: { index } })
    await w.find('[data-testid="settings-search-input"]').setValue('appearance')
    expect(w.find('[data-testid="search-hit-font-display"]').exists()).toBe(true)
    expect(w.find('[data-testid="search-hit-editor-theme"]').exists()).toBe(true)
    expect(w.find('[data-testid="search-hit-font-size"]').exists()).toBe(false)
  })

  it('matches a query against sectionLabel even when sectionId would not match', async () => {
    // "bot protection" (space) only matches the human-readable sectionLabel;
    // the raw sectionId "bot-protection" (hyphen) never contains that substring.
    const withLabel: SettingsSearchEntry[] = [
      { id: 'rate-limit', sectionId: 'bot-protection', sectionLabel: 'Bot protection', label: 'Rate limit' },
    ]
    const w = mount(SettingsSearch, { props: { index: withLabel } })
    await w.find('[data-testid="settings-search-input"]').setValue('bot protection')
    expect(w.find('[data-testid="search-hit-rate-limit"]').exists()).toBe(true)
  })

  it('caps results at 12', async () => {
    const big: SettingsSearchEntry[] = Array.from({ length: 15 }, (_, i) => ({
      id: `s${i}`, sectionId: 'general', label: `Setting ${i}`, keywords: ['widget'],
    }))
    const w = mount(SettingsSearch, { props: { index: big } })
    await w.find('[data-testid="settings-search-input"]').setValue('widget')
    expect(w.findAll('[data-testid^="search-hit-"]').length).toBe(12)
  })

  it('ArrowDown moves the highlight and Enter emits jump with the highlighted entry', async () => {
    const w = mount(SettingsSearch, { props: { index } })
    const input = w.find('[data-testid="settings-search-input"]')
    await input.setValue('font') // matches font-size, font-display, editor-theme (via keyword)
    await input.trigger('keydown', { key: 'ArrowDown' })
    await input.trigger('keydown', { key: 'Enter' })
    expect(w.emitted('jump')?.[0]).toEqual([index[1]]) // second match = font-display
  })

  it('ArrowUp does not move the highlight above the first result', async () => {
    const w = mount(SettingsSearch, { props: { index } })
    const input = w.find('[data-testid="settings-search-input"]')
    await input.setValue('font')
    await input.trigger('keydown', { key: 'ArrowUp' })
    await input.trigger('keydown', { key: 'Enter' })
    expect(w.emitted('jump')?.[0]).toEqual([index[0]]) // stayed at first match = font-size
  })

  it('Escape clears the query and closes the dropdown', async () => {
    const w = mount(SettingsSearch, { props: { index } })
    const input = w.find('[data-testid="settings-search-input"]')
    await input.setValue('font')
    expect(w.find('[data-testid="search-hit-font-size"]').exists()).toBe(true)
    await input.trigger('keydown', { key: 'Escape' })
    expect((input.element as HTMLInputElement).value).toBe('')
    expect(w.find('[data-testid^="search-hit-"]').exists()).toBe(false)
  })

  it('clicking a hit emits jump with that entry', async () => {
    const w = mount(SettingsSearch, { props: { index } })
    await w.find('[data-testid="settings-search-input"]').setValue('display')
    await w.find('[data-testid="search-hit-font-display"]').trigger('click')
    expect(w.emitted('jump')?.[0]).toEqual([index[1]])
  })

  it('Enter with no results does not emit jump', async () => {
    const w = mount(SettingsSearch, { props: { index } })
    const input = w.find('[data-testid="settings-search-input"]')
    await input.setValue('zzz-no-match')
    await input.trigger('keydown', { key: 'Enter' })
    expect(w.emitted('jump')).toBeUndefined()
  })

  it('passes the placeholder prop through to the input', () => {
    const w = mount(SettingsSearch, { props: { index, placeholder: 'Search settings' } })
    expect(w.find('[data-testid="settings-search-input"]').attributes('placeholder')).toBe('Search settings')
  })

  it('renders the section path and the type chip on each hit', async () => {
    const w = mount(SettingsSearch, { props: { index } })
    await w.find('[data-testid="settings-search-input"]').setValue('font size')
    const hit = w.find('[data-testid="search-hit-font-size"]')
    expect(hit.text()).toContain('editor') // sectionId, shown as the result's path
    expect(hit.text()).toContain('10–24 px') // typeChip
  })

  it('renders sectionLabel in the path cell instead of sectionId when given', async () => {
    const withLabel: SettingsSearchEntry[] = [
      { id: 'rate-limit', sectionId: 'bot-protection', sectionLabel: 'Bot protection', label: 'Rate limit' },
    ]
    const w = mount(SettingsSearch, { props: { index: withLabel } })
    await w.find('[data-testid="settings-search-input"]').setValue('rate limit')
    expect(w.find('[data-testid="search-hit-rate-limit"] .path').text()).toBe('Bot protection')
  })

  it('wraps the matched substring of the label in a <mark>', async () => {
    const w = mount(SettingsSearch, { props: { index } })
    await w.find('[data-testid="settings-search-input"]').setValue('Font')
    const hit = w.find('[data-testid="search-hit-font-size"]')
    expect(hit.find('mark').text()).toBe('Font')
  })

  it('does not render a <mark> when the match came from a keyword, not the label', async () => {
    const w = mount(SettingsSearch, { props: { index } })
    await w.find('[data-testid="settings-search-input"]').setValue('codemirror')
    const hit = w.find('[data-testid="search-hit-editor-theme"]')
    expect(hit.find('mark').exists()).toBe(false)
    expect(hit.text()).toContain('Editor theme')
  })

  it('emits query-change on every keystroke, including back to empty', async () => {
    const w = mount(SettingsSearch, { props: { index } })
    const input = w.find('[data-testid="settings-search-input"]')
    await input.setValue('font')
    await input.setValue('')
    expect(w.emitted('query-change')).toEqual([['font'], ['']])
  })

  it('passes the result count and current query to the results-header scoped slot', async () => {
    const w = mount(SettingsSearch, {
      props: { index },
      slots: {
        'results-header': `<template #results-header="{ count, query }"><div data-testid="results-header">{{ count }} results for "{{ query }}"</div></template>`,
      },
    })
    await w.find('[data-testid="settings-search-input"]').setValue('font') // matches font-size, font-display, editor-theme (via keyword)
    expect(w.find('[data-testid="results-header"]').text()).toBe('3 results for "font"')
  })
})

describe('SettingsSearch — combobox ARIA contract', () => {
  it('the input has role="combobox" and aria-controls pointing at the results listbox', () => {
    const w = mount(SettingsSearch, { props: { index } })
    const input = w.find('[data-testid="settings-search-input"]')
    expect(input.attributes('role')).toBe('combobox')
    expect(input.attributes('aria-controls')).toBe('settings-search-listbox')
  })

  it('aria-expanded is false while idle or when the query has no matches, true only while results are open', async () => {
    const w = mount(SettingsSearch, { props: { index } })
    const input = w.find('[data-testid="settings-search-input"]')
    expect(input.attributes('aria-expanded')).toBe('false')

    await input.setValue('font')
    expect(input.attributes('aria-expanded')).toBe('true')

    await input.setValue('zzz-no-match')
    expect(input.attributes('aria-expanded')).toBe('false')

    await input.setValue('')
    expect(input.attributes('aria-expanded')).toBe('false')
  })

  it('the results container carries id="settings-search-listbox" and role="listbox" whenever it is open', async () => {
    const w = mount(SettingsSearch, { props: { index } })
    await w.find('[data-testid="settings-search-input"]').setValue('font')
    const listbox = w.find('#settings-search-listbox')
    expect(listbox.exists()).toBe(true)
    expect(listbox.attributes('role')).toBe('listbox')
  })

  it('each result row is a stable-id role="option", and aria-activedescendant tracks the highlighted one', async () => {
    const w = mount(SettingsSearch, { props: { index } })
    const input = w.find('[data-testid="settings-search-input"]')
    await input.setValue('font') // matches font-size, font-display, editor-theme, in that order

    expect(input.attributes('aria-activedescendant')).toBe(`search-hit-${index[0]!.id}`)
    expect(w.find(`#search-hit-${index[0]!.id}`).attributes('role')).toBe('option')

    await input.trigger('keydown', { key: 'ArrowDown' })
    expect(input.attributes('aria-activedescendant')).toBe(`search-hit-${index[1]!.id}`)
    expect(w.find(`#search-hit-${index[1]!.id}`).attributes('role')).toBe('option')
  })
})
