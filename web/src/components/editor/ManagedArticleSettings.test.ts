/** ManagedArticleSettings: every setting the post page offers, in order, with each action next to what it acts on. */
import { afterEach, expect, it, vi } from 'vitest'
import { flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { defineComponent, h } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { PostStatus } from '../../api/generated'
import type { EditorMediaOperations } from '../../editor/visual/editor-host'
import type { PostSchedule } from '../../editor/visual/save-flight'
import { documentFixture } from '../../composables/visual-post/test-fixtures'
import { formatDateTime } from '../../utils/time-format'
import ManagedArticleSettings from './ManagedArticleSettings.vue'

vi.mock('@/api/client', () => ({
  listPostsLight: vi.fn(async () => [{ title: 'The first winter', slug: 'first-winter', category_slug: 'journal', parent_category: null, parent_slug: null }]),
}))

const dialog = defineComponent({ name: 'ManagedEditorDialog', props: { title: String, closeLabel: String }, setup: (props, { slots }) => () => h('div', [h('h2', props.title), slots.default?.()]) })
const imageDialog = defineComponent({ name: 'InsertImageDialog', props: { media: Object, usedNames: Array, title: String, confirmLabel: String }, emits: ['insert', 'close'], setup: () => () => h('div', { class: 'image-dialog-stub' }) })
const parentPicker = defineComponent({ name: 'ParentPicker', props: { spaceSlug: String, currentSlug: String, currentCategory: String, parentCategory: String, parentSlug: String }, emits: ['update:parent'], setup: () => () => h('div', { class: 'parent-picker-stub' }) })
const wrappers: VueWrapper[] = []
afterEach(() => { wrappers.splice(0).forEach(wrapper => wrapper.unmount()) })

const media = (url: string | null = '/media/blog/cat.png'): EditorMediaOperations => ({ list: async () => [], resolve: vi.fn(async () => url ?? undefined), upload: async () => { throw new Error('not used') } })
const published: PostStatus = { state: 'published', draftDiffers: false, liveChanged: false, scheduledFor: null, invalidPublishAt: null, draftSavedAt: 100, live: { version: 3, publishedAt: 100, publishedBy: null } }
const waiting: PostSchedule = { version: '3', savedRevision: '4', state: 'waiting', dueAt: '2026-11-14T09:00:00Z', operationId: null }
type Props = InstanceType<typeof ManagedArticleSettings>['$props']
/** `realParentPicker` renders the post list instead of a stub. */
async function mountSettings(overrides: Partial<Props> = {}, realParentPicker = false) {
  const wrapper = mount(ManagedArticleSettings, {
    props: { metadata: documentFixture().metadata, slug: 'karens-prison', category: 'journal', categories: [{ slug: 'journal', name: 'Journal' }, { slug: 'notes', name: 'Notes' }],
      schedule: null, status: null, saved: true, versionCounts: null, media: media(), defaultLicense: 'CC BY 4.0', space: 'blog', ...overrides },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { ManagedEditorDialog: dialog, InsertImageDialog: imageDialog, ...(realParentPicker ? {} : { ParentPicker: parentPicker }) } },
    attachTo: document.body,
  })
  wrappers.push(wrapper)
  await flushPromises()
  return wrapper
}
const button = (wrapper: VueWrapper, name: string, within = '') => wrapper.findAll(`${within} button`).find(item => item.text() === name)
const group = (wrapper: VueWrapper, name: string) => {
  const found = wrapper.findAll('[role="group"]').find(item => item.find(`#${item.attributes('aria-labelledby')}`).text() === name)
  if (!found) throw new Error(`no ${name} group`)
  return found
}

it('lists the fields in order and no Sharing section', async () => {
  const wrapper = await mountSettings()
  expect(wrapper.findAll('.field-name').map(item => item.text())).toEqual(['Address', 'Category', 'Tags', 'Byline', 'Date', 'Visibility', 'Cover image', 'Licence', 'Pinned to top', 'Parent post', 'Schedule', 'Versions'])
  expect(wrapper.text()).not.toContain('Sharing')
  expect(wrapper.findAll('.modal-actions button').map(item => item.text())).toEqual(['Cancel', 'Done'])
})

it('shows No cover image with Choose image, and the chosen file with Change and Remove', async () => {
  const wrapper = await mountSettings()
  const cover = group(wrapper, 'Cover image')
  expect(cover.text()).toContain('No cover image')
  await button(wrapper, 'Choose image', '.cover')!.trigger('click')
  const picker = wrapper.findComponent(imageDialog)
  expect(picker.props()).toMatchObject({ title: 'Cover image', confirmLabel: 'Choose image', usedNames: [] })
  picker.vm.$emit('insert', { name: 'cat.png', url: '/media/blog/cat.png', size: 10, kind: 'image' }); await flushPromises()
  expect(wrapper.findComponent(imageDialog).exists()).toBe(false)
  const chosen = group(wrapper, 'Cover image')
  expect(chosen.find('img').attributes('src')).toBe('/media/blog/cat.png')
  expect(chosen.find('.cover-name').text()).toBe('cat.png')
  expect(chosen.findAll('button').map(item => item.text())).toEqual(['Change', 'Remove'])
  await button(wrapper, 'Change', '.cover')!.trigger('click')
  expect(wrapper.findComponent(imageDialog).props('usedNames')).toEqual(['cat.png'])
  wrapper.findComponent(imageDialog).vm.$emit('close'); await flushPromises()
  await button(wrapper, 'Remove', '.cover')!.trigger('click')
  expect(group(wrapper, 'Cover image').text()).toContain('No cover image')
})

it('shows the cover file name without a thumbnail when the library has no such file', async () => {
  const wrapper = await mountSettings({ metadata: { ...documentFixture().metadata, cover: 'gone.png' }, media: media(null) })
  const cover = group(wrapper, 'Cover image')
  expect(cover.find('img').exists()).toBe(false)
  expect(cover.find('.cover-name').text()).toBe('gone.png')
})

it('offers the site default licence by name', async () => {
  const wrapper = await mountSettings()
  const licence = wrapper.get('.licence .select-trigger')
  expect(licence.text()).toBe('Default (CC BY 4.0)')
})

it('names the licence control by its field name, then its value, with no clear button', async () => {
  const wrapper = await mountSettings({ metadata: { ...documentFixture().metadata, license: 'CC-BY-SA-4.0' } })
  const licence = wrapper.get('.licence .select-trigger')
  expect(licence.attributes('aria-label')).toBeUndefined()
  const ids = licence.attributes('aria-labelledby')!.split(' ')
  expect(ids.map(id => wrapper.get(`[id="${id}"]`).text())).toEqual(['Licence', 'CC BY-SA 4.0'])
  expect(wrapper.find('.licence button[aria-label="Clear"]').exists()).toBe(false)
})

it('shows a licence outside the list and keeps it', async () => {
  const wrapper = await mountSettings({ metadata: { ...documentFixture().metadata, license: 'My own terms' } })
  expect(wrapper.get('.licence .select-trigger').text()).toBe('My own terms')
  await wrapper.get('form').trigger('submit')
  expect(wrapper.emitted('apply')![0]![0]).toMatchObject({ metadata: { license: 'My own terms' } })
})

it('applies pinned, licence, cover and parent into the metadata', async () => {
  const wrapper = await mountSettings()
  const pinned = wrapper.get('button[role="switch"][aria-label="Pinned to top"]')
  expect(pinned.attributes('aria-checked')).toBe('false')
  await pinned.trigger('click')
  wrapper.findComponent({ name: 'LicensePicker' }).vm.$emit('update:modelValue', 'CC-BY-SA-4.0')
  await button(wrapper, 'Choose image', '.cover')!.trigger('click')
  wrapper.findComponent(imageDialog).vm.$emit('insert', { name: 'cat.png', url: '/media/blog/cat.png', size: 10, kind: 'image' })
  const parent = group(wrapper, 'Parent post')
  expect(parent.text()).toContain('None')
  await button(wrapper, 'Change', '.parent-row')!.trigger('click')
  const picker = wrapper.findComponent(parentPicker)
  expect(picker.props()).toMatchObject({ spaceSlug: 'blog', currentSlug: 'karens-prison', currentCategory: 'journal' })
  picker.vm.$emit('update:parent', { category: 'journal', slug: 'first-winter' }); await flushPromises()
  expect(group(wrapper, 'Parent post').find('.parent-name').text()).toBe('The first winter')
  await wrapper.get('form').trigger('submit')
  expect(wrapper.emitted('apply')![0]![0]).toMatchObject({ metadata: { sticky: true, license: 'CC-BY-SA-4.0', cover: 'cat.png', parentCategory: 'journal', parentSlug: 'first-winter' } })
})

it('keeps the site default licence as no licence', async () => {
  const wrapper = await mountSettings({ metadata: { ...documentFixture().metadata, license: 'CC-BY-4.0' } })
  wrapper.findComponent({ name: 'LicensePicker' }).vm.$emit('update:modelValue', '')
  await wrapper.get('form').trigger('submit')
  expect(wrapper.emitted('apply')![0]![0]).toMatchObject({ metadata: { license: null } })
})

it('shows Not scheduled with Schedule, or the time with Change and Cancel', async () => {
  const none = await mountSettings()
  const empty = group(none, 'Schedule')
  expect(empty.find('.row-value').text()).toBe('Not scheduled')
  expect(empty.findAll('button').map(item => item.text())).toEqual(['Schedule'])
  await empty.get('button').trigger('click')
  expect(none.emitted('schedule')).toHaveLength(1)
  const set = await mountSettings({ schedule: waiting })
  const row = group(set, 'Schedule')
  expect(row.find('.row-value').text()).toBe(formatDateTime(waiting.dueAt, 'en'))
  expect(row.findAll('button').map(item => item.text())).toEqual(['Change', 'Cancel'])
  await row.findAll('button')[0]!.trigger('click')
  await row.findAll('button')[1]!.trigger('click')
  expect(set.emitted('schedule')).toHaveLength(1)
  expect(set.emitted('cancelSchedule')).toHaveLength(1)
})

it('shows version counts with Open', async () => {
  const wrapper = await mountSettings({ versionCounts: { published: 4, drafts: 5 } })
  const versions = group(wrapper, 'Versions')
  expect(versions.find('.row-value').text()).toBe('4 published, 5 drafts')
  await versions.get('button').trigger('click')
  expect(wrapper.emitted('versions')).toHaveLength(1)
  const loading = await mountSettings({ versionCounts: null })
  expect(group(loading, 'Versions').find('.row-value').text()).toBe('')
  expect(group(loading, 'Versions').get('button').text()).toBe('Open')
  const unsaved = await mountSettings({ saved: false })
  expect(unsaved.findAll('.field-name').map(item => item.text())).not.toContain('Versions')
})

it('shows Unpublish only for published posts', async () => {
  const draft = await mountSettings({ status: { ...published, state: 'draft', live: null } })
  expect(button(draft, 'Unpublish')).toBeUndefined()
  expect(button(draft, 'Delete article')).toBeDefined()
  const live = await mountSettings({ status: published })
  await button(live, 'Unpublish')!.trigger('click')
  expect(live.emitted('unpublish')).toHaveLength(1)
  await button(live, 'Delete article')!.trigger('click')
  expect(live.emitted('delete')).toHaveLength(1)
  const unsaved = await mountSettings({ saved: false })
  expect(button(unsaved, 'Delete article')).toBeUndefined()
})

it('shows no Unpublish for a published post opened from its file before its first save', async () => {
  const wrapper = await mountSettings({ saved: false, status: published })
  expect(button(wrapper, 'Unpublish')).toBeUndefined()
  expect(wrapper.find('.post-actions').exists()).toBe(false)
})

it('the address field keeps its prefix and its address-in-use error', async () => {
  const wrapper = await mountSettings({ addressInUse: true })
  expect(wrapper.get('.address-prefix').text()).toBe('/journal/')
  const input = wrapper.get('.address-field input')
  expect(input.attributes('aria-invalid')).toBe('true')
  expect(wrapper.get(`#${input.attributes('aria-describedby')}`).text()).toBe('Address in use')
  await input.setValue('karens-prison-east')
  expect(wrapper.emitted('addressEdited')).toHaveLength(1)
})

const parentChange = (wrapper: VueWrapper) => group(wrapper, 'Parent post').findAll('button').find(item => item.text() === 'Change')!
const withParent = (parentCategory: string | null, parentSlug: string | null) => ({ metadata: { ...documentFixture().metadata, parentCategory, parentSlug } })

it('Change opens the post list with the search field focused', async () => {
  const wrapper = await mountSettings({}, true)
  await parentChange(wrapper).trigger('click'); await flushPromises()
  const search = group(wrapper, 'Parent post').get('input[role="combobox"]')
  expect(search.attributes('aria-label')).toBe('Search posts…')
  expect(document.activeElement).toBe(search.element)
  expect(group(wrapper, 'Parent post').findAll('[role="option"]').map(option => option.find('.option-title').text())).toEqual(['None', 'The first winter'])
  expect(group(wrapper, 'Parent post').text()).not.toContain('Top-level page')
})

it('choosing None clears the parent', async () => {
  const wrapper = await mountSettings(withParent('journal', 'first-winter'), true)
  expect(group(wrapper, 'Parent post').get('.parent-name').text()).toBe('The first winter')
  await parentChange(wrapper).trigger('click'); await flushPromises()
  await group(wrapper, 'Parent post').findAll('[role="option"]')[0]!.trigger('click'); await flushPromises()
  expect(group(wrapper, 'Parent post').find('[role="listbox"]').exists()).toBe(false)
  expect(group(wrapper, 'Parent post').get('.parent-none').text()).toBe('None')
  expect(document.activeElement).toBe(parentChange(wrapper).element)
  await wrapper.get('form').trigger('submit')
  expect(wrapper.emitted('apply')![0]![0]).toMatchObject({ metadata: { parentCategory: null, parentSlug: null } })
})

it('Escape closes the list and returns focus to Change', async () => {
  const wrapper = await mountSettings({}, true)
  await parentChange(wrapper).trigger('click'); await flushPromises()
  await group(wrapper, 'Parent post').get('input[role="combobox"]').trigger('keydown', { key: 'Escape' }); await flushPromises()
  expect(group(wrapper, 'Parent post').find('[role="listbox"]').exists()).toBe(false)
  expect(document.activeElement).toBe(parentChange(wrapper).element)
})

it("a parent in the post's own category written without its category shows its title", async () => {
  const wrapper = await mountSettings(withParent(null, 'first-winter'), true)
  expect(group(wrapper, 'Parent post').get('.parent-name').text()).toBe('The first winter')
  await parentChange(wrapper).trigger('click'); await flushPromises()
  const chosen = group(wrapper, 'Parent post').findAll('[role="option"]').filter(option => option.attributes('aria-selected') === 'true')
  expect(chosen.map(option => option.find('.option-title').text())).toEqual(['The first winter'])
  await wrapper.get('form').trigger('submit')
  expect(wrapper.emitted('apply')![0]![0]).toMatchObject({ metadata: { parentCategory: null, parentSlug: 'first-winter' } })
})

it('reads a cover stored as a media address as its library name', async () => {
  const operations = media()
  const wrapper = await mountSettings({ metadata: { ...documentFixture().metadata, cover: '/media/blog/cat.png' }, media: operations })
  expect(operations.resolve).toHaveBeenCalledWith('blog/cat.png')
  const cover = group(wrapper, 'Cover image')
  expect(cover.get('img').attributes('src')).toBe('/media/blog/cat.png')
  expect(cover.get('.cover-name').text()).toBe('cat.png')
  await wrapper.get('form').trigger('submit')
  expect(wrapper.emitted('apply')![0]![0]).toMatchObject({ metadata: { cover: 'blog/cat.png' } })
})

it('moves focus to Change after choosing a cover, and to Choose image after Remove', async () => {
  const wrapper = await mountSettings()
  await button(wrapper, 'Choose image', '.cover')!.trigger('click')
  wrapper.findComponent(imageDialog).vm.$emit('insert', { name: 'cat.png', url: '/media/blog/cat.png', size: 10, kind: 'image' }); await flushPromises()
  expect(document.activeElement).toBe(button(wrapper, 'Change', '.cover')!.element)
  await button(wrapper, 'Remove', '.cover')!.trigger('click'); await flushPromises()
  expect(document.activeElement).toBe(button(wrapper, 'Choose image', '.cover')!.element)
})

it('counts a single draft in the singular', async () => {
  const wrapper = await mountSettings({ versionCounts: { published: 1, drafts: 1 } })
  expect(group(wrapper, 'Versions').find('.row-value').text()).toBe('1 published, 1 draft')
})

it('says that the schedule of a post opened from its file is blocked, until it has a new time', async () => {
  const status: PostStatus = { ...published, state: 'scheduleBlocked', scheduledFor: waiting.dueAt, live: null }
  const row = group(await mountSettings({ status }), 'Schedule')
  expect(row.get('.row-value').text()).toBe(`Schedule blocked: ${formatDateTime(waiting.dueAt, 'en')}`)
  expect(row.get('.row-value').classes()).not.toContain('muted')
  expect(row.findAll('button').map(item => item.text())).toEqual(['Change'])
  expect(group(await mountSettings({ status, schedule: waiting }), 'Schedule').get('.row-value').text()).toBe(formatDateTime(waiting.dueAt, 'en'))
  expect(group(await mountSettings({ status, schedule: { ...waiting, state: 'cancelled' } }), 'Schedule').get('.row-value').text()).toContain('Schedule blocked')
})

it('says when a schedule is blocked or already queued', async () => {
  const blocked = await mountSettings({ schedule: { ...waiting, state: 'blocked' } })
  const row = group(blocked, 'Schedule')
  expect(row.find('.row-value').text()).toBe(`Schedule blocked: ${formatDateTime(waiting.dueAt, 'en')}`)
  expect(row.findAll('button').map(item => item.text())).toEqual(['Change', 'Cancel'])
  const queued = await mountSettings({ schedule: { ...waiting, state: 'admitted' } })
  expect(group(queued, 'Schedule').find('.row-value').text()).toBe(`Publication queued: ${formatDateTime(waiting.dueAt, 'en')}`)
  expect(group(queued, 'Schedule').findAll('button').map(item => item.text())).toEqual(['Change'])
})
