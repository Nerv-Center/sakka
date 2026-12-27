import { HttpError } from '@/api/http-error'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { mount, flushPromises, enableAutoUnmount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import PostTable from './PostTable.vue'
import postTableSource from './PostTable.vue?raw'
import Badge from '@/components/ui/Badge.vue'
import type { PostEntry } from '@/api/types'
import { DEFAULT_POST_COLUMNS } from './post-columns'
import panelSource from '@/components/ui/AnchoredPanel.vue?raw'

// happy-dom has no popover API; the fake toggles AnchoredPanel from its trigger.
vi.mock('mood-web/vue', async importOriginal => ({ ...await importOriginal<typeof import('mood-web/vue')>(), usePopover: (await import('../../../test/fake-use-popover')).fakeUsePopover() }))
vi.mock('@/composables/useLocale', () => ({ useLocale: () => ({ formatDate: (d: string) => d }) }))
enableAutoUnmount(afterEach)
const post = (slug: string, modified: number): PostEntry => ({
  slug, title: slug, summary: 'A useful summary', space: 'example', category: 'general', date: '2026-01-01',
  modified, tags: ['sakka'], draft: false, sticky: false, content_type: 'post', publish_at: null,
  visibility: 'public', parent_category: null, parent_slug: null, license: null, cover: null, last_editor: null,
})
const first = post('First', 1000)
const second = post('Second', 2000)
function render(savePost = vi.fn().mockResolvedValue(undefined), extra = {}) {
  return mount(PostTable, { attachTo: document.body,
    props: { posts: [first, second], allTags: [], quickEditSaving: false, savePost, defaultLicense: () => 'CC BY 4.0', ...extra },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
      stubs: { RouterLink: { template: '<a><slot /></a>' }, LicensePicker: true, SearchSelect: true } },
  })
}
beforeEach(() => vi.stubGlobal('localStorage', { getItem: () => null, setItem: vi.fn() }))
afterEach(() => vi.unstubAllGlobals())

describe('PostTable interactions', () => {
  it('defaults to most recently modified and exposes keyboard sorting with aria-sort', async () => {
    const w = render()
    expect(w.findAll('tbody > tr')[0]!.text()).toContain('Second')
    const title = w.findAll('th').find(th => th.text().includes('Title'))!
    await title.get('button').trigger('click')
    expect(title.attributes('aria-sort')).toBe('ascending')
    expect(w.findAll('tbody > tr')[0]!.text()).toContain('First')
    expect(w.findAll('th').some(th => th.text().includes('Published'))).toBe(false)
  })
  it('greys the disabled buttons of the selection like those of the row menu', () => {
    const rule = (source: string, button: string) => source.match(new RegExp(`${button}:disabled\\)?\\s*\\{([^}]*)\\}`))?.[1]
    expect(rule(postTableSource, '\\.post-selection button')).toBeDefined()
    expect(rule(postTableSource, '\\.post-selection button')).toBe(rule(panelSource, '\\.panel-option'))
  })
  it('labels selection and reports a partially selected list', async () => {
    const w = render()
    await w.get('input[aria-label="Select First"]').setValue(true)
    const all = w.get<HTMLInputElement>('input[aria-label="Select all posts"]')
    expect(all.element.indeterminate).toBe(true)
    expect(w.text()).toContain('1 selected')
    await all.setValue(true)
    expect(w.text()).toContain('2 selected')
  })
  it('keeps edits through pending and failed saves, retries, and closes only on success', async () => {
    let reject!: (reason: Error) => void
    const save = vi.fn().mockImplementationOnce(() => new Promise<void>((_, no) => { reject = no }))
      .mockResolvedValueOnce(undefined)
    const w = render(save)
    await w.get('button[aria-label="Actions for First"]').trigger('click')
    await flushPromises()
    const edit = [...document.querySelectorAll<HTMLButtonElement>('button')].find(b => b.textContent?.trim() === 'Quick edit')!
    edit.click()
    await flushPromises()
    await w.get('input[aria-label="Title"]').setValue('Edited title')
    await w.get('form').trigger('submit')
    expect(w.get<HTMLInputElement>('input[aria-label="Title"]').element.value).toBe('Edited title')
    reject(new Error('Unavailable'))
    await flushPromises()
    expect(w.get('[role="alert"]').text()).toContain('Couldn’t save changes')
    expect(w.get<HTMLInputElement>('input[aria-label="Title"]').element.value).toBe('Edited title')
    expect(w.get('button[type="submit"]').text()).toBe('Retry')
    await w.get('form').trigger('submit')
    await flushPromises()
    expect(save).toHaveBeenCalledTimes(2)
    expect(save).toHaveBeenLastCalledWith(first, { title: 'Edited title' })
    expect(w.find('form').exists()).toBe(false)
  })
  it.each([[400, false], [403, false], [404, false], [409, false], [422, false], [408, true], [429, true], [500, true], [503, true]])('says why a quick edit was refused with %s, and offers Retry only when that can change', async (status, retry) => {
    const refusal = 'Open this post in the editor to publish or schedule it.'
    const w = render(vi.fn().mockRejectedValue(new HttpError(refusal, status)))
    await w.get('button[aria-label="Actions for First"]').trigger('click')
    await flushPromises()
    document.querySelector<HTMLButtonElement>('[data-state="open"] .panel-option')!.click()
    await flushPromises()
    await w.get('input[aria-label="Title"]').setValue('Edited title')
    await w.get('form').trigger('submit')
    await flushPromises()
    expect(w.get('[role="alert"]').text()).toBe(retry ? 'Couldn’t save changes. Try again.' : refusal)
    expect(w.get('button[type="submit"]').text()).toBe(retry ? 'Retry' : 'Save')
    expect(w.get<HTMLInputElement>('input[aria-label="Title"]').element.value).toBe('Edited title')
  })
  it('offers only the quick edit in the menu of a post that is changed in part', async () => {
    const w = render(undefined, { posts: [{ ...first, limited_editing: true }, second] })
    for (const [title, limited] of [['First', true], ['Second', false]] as const) {
      await w.get(`button[aria-label="Actions for ${title}"]`).trigger('click')
      await flushPromises()
      const options = [...document.querySelectorAll<HTMLButtonElement>('[data-state="open"] .panel-option')]
      expect(options.map(option => option.disabled)).toEqual([false, limited, limited])
      options[0]!.click()
      await flushPromises()
    }
  })
  it('offers no move and no trash for a selection with a post that is changed in part', async () => {
    const w = render(undefined, { posts: [{ ...first, limited_editing: true }, second] })
    const disabled = () => w.findAll<HTMLButtonElement>('.post-selection button').map(button => button.element.disabled)
    await w.get('input[aria-label="Select Second"]').setValue(true)
    expect(disabled()).toEqual([false, false, false])
    await w.get('input[aria-label="Select First"]').setValue(true)
    expect(disabled()).toEqual([true, true, false])
    await w.get('input[aria-label="Select First"]').setValue(false)
    expect(disabled()).toEqual([false, false, false])
  })
  it('preserves wiki hierarchy and selection when collapsed', async () => {
    const parent = { ...first, title: 'Parent' }
    const child = { ...second, title: 'Child', parent_slug: first.slug }
    const w = render(undefined, { posts: [parent, child], tree: true })
    await flushPromises()
    expect(w.findAll('tbody > tr').map(r => r.text())).toHaveLength(2)
    await w.get('button[aria-label="Collapse Parent"]').trigger('click')
    expect(w.findAll('tbody > tr')).toHaveLength(1)
    await w.get('button[aria-label="Expand Parent"]').trigger('click')
    expect(w.findAll('tbody > tr')).toHaveLength(2)
  })
  it('shows a long location on one cut line with the full path in its title', () => {
    const space = 'kyoto-night-market-field-notes-and-collected-recipes-from-the-old-quarter'
    const w = render(undefined, { posts: [{ ...first, space }] })
    const location = w.get('td.location-cell .post-category')
    expect(location.text()).toBe(`${space}/general`)
    expect(location.attributes('title')).toBe(`${space}/general`)
    expect(postTableSource).toMatch(/\.post-category\s*\{[^}]*white-space:\s*nowrap/)
    expect(postTableSource).toMatch(/\.post-category\s*\{[^}]*overflow:\s*hidden/)
    expect(postTableSource).toMatch(/\.post-category\s*\{[^}]*text-overflow:\s*ellipsis/)
    // A bounded column: wide enough for a short path, never wider than the
    // maximum, and the Title column (no width) takes the rest.
    expect(postTableSource).toMatch(/\.location-cell\s*\{[^}]*width:\s*clamp\(\d+px,\s*[\d.]+cqi,\s*\d+px\)/)
    expect(postTableSource).not.toMatch(/\.location-cell\s*\{[^}]*overflow-wrap/)
  })
  it('names only the category in the space view, in a narrower column', () => {
    const w = render(undefined, { posts: [first], hideSpace: true })
    expect(w.get('td.location-cell .post-category').attributes('title')).toBe('general')
    expect(w.get('table').classes()).toContain('category-only')
    expect(postTableSource).toMatch(/\.category-only \.location-cell\s*\{[^}]*width:\s*clamp\(\d+px,\s*[\d.]+cqi,\s*\d+px\)/)
  })
  it('marks private and unlisted posts beside their status', () => {
    const third = post('Third', 3000)
    const w = render(undefined, { posts: [{ ...first, visibility: 'private' }, { ...second, visibility: 'unlisted' }, third] })
    const status = (title: string) => w.findAll('tbody > tr').find(row => row.text().includes(title))!.get('.status-cell')
    const badge = (title: string, text: string) => w.findAllComponents(Badge)
      .find(b => status(title).element.contains(b.element) && b.text() === text)
    expect(status('First').text()).toContain('Published')
    expect(badge('First', 'Private')?.props('variant')).toBe('private')
    expect(status('First').text()).not.toContain('Unlisted')
    expect(badge('Second', 'Unlisted')?.props('variant')).toBe('unlisted')
    expect(status('Second').text()).not.toContain('Private')
    expect(status('Third').text()).not.toMatch(/Private|Unlisted/)
  })
  it('shows Published and Changes not published badges for a published row', () => {
    const live: PostEntry = { ...first, draft: true, status: {
      state: 'published', draftDiffers: true, liveChanged: false, scheduledFor: null, invalidPublishAt: null, draftSavedAt: 2000, live: null,
    } }
    const w = render(undefined, { posts: [live] })
    const status = w.get('tbody .status-cell')
    const badges = w.findAllComponents(Badge).filter(b => status.element.contains(b.element)).map(b => [b.props('variant'), b.text()])
    expect(badges).toEqual([['published', 'Published'], ['warning', 'Changes not published']])
    expect(status.find('.status-pill').exists()).toBe(false)
    expect(status.find('button').exists()).toBe(false)
  })
  it('shows the date of a live post whose saved draft is not published', () => {
    const live: PostEntry = { ...first, draft: true, date: '2026-03-04', status: {
      state: 'published', draftDiffers: true, liveChanged: false, scheduledFor: null, invalidPublishAt: null, draftSavedAt: 2000, live: null,
    } }
    const w = render(undefined, { posts: [live], columns: [...DEFAULT_POST_COLUMNS, 'date'] })
    expect(w.get('tbody td.date-cell').text()).toBe('Mar 4, 2026')
  })
  it('keeps the Draft badge for a draft row', () => {
    const draft: PostEntry = { ...first, draft: true, status: {
      state: 'draft', draftDiffers: false, liveChanged: false, scheduledFor: null, invalidPublishAt: null, draftSavedAt: 2000, live: null,
    } }
    const w = render(undefined, { posts: [draft] })
    const status = w.get('tbody .status-cell')
    const badge = w.findAllComponents(Badge).find(b => status.element.contains(b.element) && b.text() === 'Draft')
    expect(badge?.props('variant')).toBe('draft')
    expect(status.text()).not.toContain('Changes not published')
  })
  it('shows Schedule blocked instead of Draft, with no title and no date', () => {
    const blocked: PostEntry = { ...first, draft: true, status: { state: 'scheduleBlocked', draftDiffers: false, liveChanged: false, scheduledFor: '2026-12-26T09:00:00Z', invalidPublishAt: null, draftSavedAt: null, live: null } }
    const w = render(undefined, { posts: [blocked], columns: [...DEFAULT_POST_COLUMNS, 'date'] })
    const status = w.get('tbody .status-cell')
    const badges = w.findAllComponents(Badge).filter(b => status.element.contains(b.element))
    expect(badges.map(b => [b.props('variant'), b.text(), b.attributes('title')])).toEqual([['warning', 'Schedule blocked', undefined]])
    expect(w.get('tbody td.date-cell').text()).toBe('—')
  })
  it('shows an invalid publish time as a warning badge with the stored value in its title', () => {
    const fromServer: PostEntry = { ...first, publish_at: '2099-06-01 09:00', status: {
      state: 'invalidPublishAt', draftDiffers: false, liveChanged: false, scheduledFor: null, invalidPublishAt: '2099-06-01 09:00', draftSavedAt: 2000, live: null,
    } }
    const withoutStatus: PostEntry = { ...second, publish_at: 'soon' }
    const w = render(undefined, { posts: [fromServer, withoutStatus] })
    const badges = w.findAllComponents(Badge).filter(b => b.text() === 'Invalid publish time')
    expect(badges.map(b => [b.props('variant'), b.attributes('title')]).sort()).toEqual([
      ['warning', 'Stored value: 2099-06-01 09:00'],
      ['warning', 'Stored value: soon'],
    ])
  })
})


it('updates the Scheduled badge of an entry without a server status when its time arrives', async () => {
  vi.useFakeTimers()
  try {
    vi.setSystemTime(new Date('2026-10-12T00:00:00Z'))
    const w = render(undefined, { posts: [{ ...first, publish_at: '2026-10-12T00:01:00Z' }] })
    expect(w.get('tbody').text()).toContain('Scheduled')
    await vi.advanceTimersByTimeAsync(60000)
    expect(w.get('tbody').text()).toContain('Published')
    expect(w.get('tbody').text()).not.toContain('Scheduled')
    w.unmount()
    expect(vi.getTimerCount()).toBe(0)
  } finally { vi.useRealTimers() }
})

it('a server-scheduled row stays Scheduled after its time passes', async () => {
  vi.useFakeTimers()
  try {
    vi.setSystemTime(new Date('2026-10-12T00:00:00Z'))
    const scheduled: PostEntry = { ...first, publish_at: '2026-10-12T00:01:00Z', status: {
      state: 'scheduled', draftDiffers: false, liveChanged: false, scheduledFor: '2026-10-12T00:01:00Z', invalidPublishAt: null, draftSavedAt: null, live: null,
    } }
    const w = render(undefined, { posts: [scheduled] })
    expect(w.get('tbody .status-cell').text()).toContain('Scheduled')
    await vi.advanceTimersByTimeAsync(120000)
    expect(w.get('tbody .status-cell').text()).toContain('Scheduled')
    expect(w.get('tbody .status-cell').text()).not.toContain('Published')
  } finally { vi.useRealTimers() }
})
