import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { config, flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import InsertImageDialog from './InsertImageDialog.vue'
import { MediaUploadError, type EditorMediaOperations, type MediaItem, type MediaUpload, type UploadUsageFigure } from '../../editor/visual/editor-host'
import { dialogCall, fakeUseDialog } from '../../../test/fake-use-dialog'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } })]
// Focus, Escape and focus return are mood-web's, tested there in real browsers.
const useDialog = vi.hoisted(() => vi.fn())
vi.mock('mood-web/vue', () => ({ useDialog }))
beforeEach(() => { useDialog.mockReset(); useDialog.mockImplementation(fakeUseDialog(vi.fn())) })

const LONG = 'blog/east-wing-floorplan-revised-final-version-3-with-guard-posts.png'
const image = (name: string, size = 2048): MediaItem => ({ name, url: `/media/${name}`, size, kind: 'image' })
const library = [image('blog/cat.png'), image('blog/dog.png', 1_500_000), image(LONG), image('blog/gate.webp'), image('blog/yard.jpg')]
type Operations = EditorMediaOperations & { list: ReturnType<typeof vi.fn>; upload: ReturnType<typeof vi.fn> }
function operations(items: MediaItem[] | Promise<MediaItem[]> = library): Operations {
  return { list: vi.fn(async () => items), resolve: async () => undefined, upload: vi.fn(async () => { throw new MediaUploadError('server') }) } as Operations
}
const mounted: VueWrapper[] = []
afterEach(() => { for (const wrapper of mounted.splice(0)) wrapper.unmount(); document.body.innerHTML = '' })
async function fixture(media = operations(), usedNames: string[] = ['blog/cat.png', 'blog/dog.png', 'blog/missing.png']) {
  const wrapper = mount(InsertImageDialog, { props: { media, usedNames, title: 'Insert image', confirmLabel: 'Insert' }, attachTo: document.body })
  mounted.push(wrapper)
  await flushPromises()
  return wrapper
}
const cards = (wrapper: VueWrapper) => wrapper.findAll('.image-card')
const insertButton = (wrapper: VueWrapper) => wrapper.findAll('button').find(button => button.text() === 'Insert')!
const pill = (wrapper: VueWrapper, label: RegExp) => wrapper.findAll('[role="radio"]').find(button => label.test(button.text()))!
async function choose(wrapper: VueWrapper, file: File) {
  const input = wrapper.get('input[type="file"]')
  Object.defineProperty(input.element, 'files', { configurable: true, value: [file] })
  await input.trigger('change')
}
const png = (name = 'new.png') => new File(['x'], name, { type: 'image/png' })

describe('insert image dialog', () => {
  it('disables Insert until a thumbnail is selected', async () => {
    const wrapper = await fixture()
    expect(insertButton(wrapper).attributes('disabled')).toBeDefined()
    await cards(wrapper)[1]!.trigger('click')
    expect(cards(wrapper)[1]!.attributes('aria-pressed')).toBe('true')
    expect(insertButton(wrapper).attributes('disabled')).toBeUndefined()
    await cards(wrapper)[1]!.trigger('click')
    expect(cards(wrapper)[1]!.attributes('aria-pressed')).toBe('true')
    await cards(wrapper)[0]!.trigger('click')
    expect(cards(wrapper).map(card => card.attributes('aria-pressed'))).toEqual(['true', 'false', 'false', 'false', 'false'])
    await insertButton(wrapper).trigger('click')
    expect(wrapper.emitted('insert')).toEqual([[library[0]]])
  })

  it('passes the library alt text and caption through when the host reads them', async () => {
    const media = { ...operations(), details: vi.fn(async () => ({ alt: 'A grey cat', caption: 'Mochi' })) }
    const wrapper = await fixture(media)
    await cards(wrapper)[0]!.trigger('click')
    await insertButton(wrapper).trigger('click')
    await flushPromises()
    expect(media.details).toHaveBeenCalledWith('blog/cat.png', expect.any(AbortSignal))
    expect(wrapper.emitted('insert')).toEqual([[{ ...library[0], alt: 'A grey cat', caption: 'Mochi' }]])
  })

  it('inserts without alt text and caption when the host cannot read them', async () => {
    const media = { ...operations(), details: vi.fn(async () => { throw new Error('offline') }) }
    const wrapper = await fixture(media)
    await cards(wrapper)[0]!.trigger('click')
    await insertButton(wrapper).trigger('click')
    await flushPromises()
    expect(wrapper.emitted('insert')).toEqual([[library[0]]])
  })

  it('filters by name and by this post with counts', async () => {
    const wrapper = await fixture()
    expect(pill(wrapper, /^All media/).text()).toBe('All media (5)')
    expect(pill(wrapper, /^All media/).attributes('aria-checked')).toBe('true')
    expect(pill(wrapper, /^This post/).text()).toBe('This post (2)')
    expect(cards(wrapper)).toHaveLength(5)
    await pill(wrapper, /^This post/).trigger('click')
    expect(cards(wrapper).map(card => card.attributes('title'))).toEqual(['blog/cat.png', 'blog/dog.png'])
    await wrapper.get('input[type="search"]').setValue('  DOG ')
    expect(cards(wrapper).map(card => card.attributes('title'))).toEqual(['blog/dog.png'])
    await pill(wrapper, /^All media/).trigger('click')
    await wrapper.get('input[type="search"]').setValue('blog')
    expect(cards(wrapper)).toHaveLength(0)
    expect(wrapper.text()).toContain('No matches')
  })

  it('clears a selection the search hides', async () => {
    const wrapper = await fixture()
    await cards(wrapper)[0]!.trigger('click')
    await wrapper.get('input[type="search"]').setValue('gate')
    expect(insertButton(wrapper).attributes('disabled')).toBeDefined()
    await wrapper.get('input[type="search"]').setValue('')
    expect(cards(wrapper).every(card => card.attributes('aria-pressed') === 'false')).toBe(true)
  })

  it('shows the empty state with Upload', async () => {
    const wrapper = await fixture(operations([]))
    expect(wrapper.text()).toContain('No images in this space yet.')
    expect(pill(wrapper, /^This post/).text()).toBe('This post (0)')
    expect(pill(wrapper, /^All media/).text()).toBe('All media (0)')
    expect(wrapper.findAll('button').filter(button => button.text() === 'Upload')).toHaveLength(1)
    expect(wrapper.find('.empty-upload').exists()).toBe(true)
  })

  it('shows loading, then a list failure with Retry', async () => {
    let fail!: (error: unknown) => void
    const media = operations()
    media.list.mockImplementationOnce(() => new Promise((_, reject) => { fail = reject }))
    const wrapper = await fixture(media)
    expect(wrapper.text()).toContain('Loading images')
    fail(new Error('offline')); await flushPromises()
    expect(wrapper.text()).toContain('Could not load images.')
    await wrapper.findAll('button').find(button => button.text() === 'Retry')!.trigger('click')
    await flushPromises()
    expect(media.list).toHaveBeenCalledTimes(2)
    expect(cards(wrapper)).toHaveLength(5)
    expect(wrapper.text()).not.toContain('Could not load images.')
  })

  it('selects a finished upload', async () => {
    const media = operations()
    let finish!: (item: MediaItem) => void, request!: MediaUpload
    media.upload.mockImplementationOnce((value: MediaUpload) => { request = value; return new Promise(resolve => { finish = resolve }) })
    const wrapper = await fixture(media)
    await pill(wrapper, /^This post/).trigger('click')
    await wrapper.get('input[type="search"]').setValue('cat')
    await choose(wrapper, png())
    expect(request).toMatchObject({ name: 'new.png' })
    expect(media.upload.mock.calls[0]![1]).toBeInstanceOf(AbortSignal)
    request.onProgress!(40, 100); await wrapper.vm.$nextTick()
    const progress = wrapper.get('progress')
    expect(progress.attributes('aria-label')).toBe('new.png')
    expect((progress.element as HTMLProgressElement).value).toBe(40)
    expect((progress.element as HTMLProgressElement).max).toBe(100)
    expect(wrapper.findAll('button').find(button => button.text() === 'Upload')!.attributes('disabled')).toBeDefined()
    expect(insertButton(wrapper).attributes('disabled')).toBeDefined()
    finish(image('blog/new.png', 900)); await flushPromises()
    expect(wrapper.find('progress').exists()).toBe(false)
    expect(pill(wrapper, /^All media/).attributes('aria-checked')).toBe('true')
    expect((wrapper.get('input[type="search"]').element as HTMLInputElement).value).toBe('')
    expect(cards(wrapper)[0]!.attributes('title')).toBe('blog/new.png')
    expect(cards(wrapper)[0]!.attributes('aria-pressed')).toBe('true')
    await insertButton(wrapper).trigger('click')
    expect(wrapper.emitted('insert')).toEqual([[image('blog/new.png', 900)]])
  })

  it('selects an upload into an empty library and replaces a file of the same name', async () => {
    const media = operations([])
    media.upload.mockResolvedValueOnce(image('blog/new.png', 900)).mockResolvedValueOnce(image('blog/new.png', 1200))
    const wrapper = await fixture(media)
    await choose(wrapper, png()); await flushPromises()
    await choose(wrapper, png()); await flushPromises()
    expect(cards(wrapper).map(card => card.text())).toEqual([expect.stringContaining('1.2 kB')])
    expect(cards(wrapper)[0]!.attributes('aria-pressed')).toBe('true')
  })

  it.each([
    ['too_large', undefined, 'Upload failed: the file is too large.'],
    ['signed_out', undefined, 'Upload failed: you are signed out.'],
    ['name_taken', undefined, 'Upload failed: a file with this name already exists.'],
    ['unsupported_type', undefined, 'Upload failed: this file type is not supported.'],
    ['timed_out', undefined, 'Upload failed: the upload took too long.'],
    ['no_response', undefined, 'Upload failed: the server did not respond.'],
    ['server', 'Disk full', 'Upload failed: Disk full.'],
    ['server', 'Your upload limit is reached.', 'Upload failed: Your upload limit is reached.'],
    ['server', '', 'Upload failed: the server returned an error.'],
    ['over_limit', undefined, 'Upload failed: the upload limit is reached.'],
  ] as const)('shows the reason when an upload fails (%s %s)', async (code, detail, message) => {
    const media = operations()
    media.upload.mockRejectedValueOnce(new MediaUploadError(code, detail))
    const wrapper = await fixture(media)
    await choose(wrapper, png()); await flushPromises()
    expect(wrapper.text()).toContain(message)
    expect(wrapper.text()).not.toContain(`${message}.`)
    expect(wrapper.find('progress').exists()).toBe(false)
    media.upload.mockImplementationOnce(() => new Promise(() => {}))
    await choose(wrapper, png()); await flushPromises()
    expect(wrapper.text()).not.toContain('Upload failed')
  })

  it('shows an over_limit refusal as the server wrote it', async () => {
    const refusal = 'Could not upload new.png: your upload limit is reached, 1.9 GB of 2.0 GB used. This file is 38.6 MB.'
    const media = operations()
    media.upload.mockRejectedValueOnce(new MediaUploadError('over_limit', refusal))
    const wrapper = await fixture(media)
    await choose(wrapper, png()); await flushPromises()
    expect(wrapper.get('.dialog-banner').text()).toBe(refusal)
    expect(wrapper.text()).not.toContain('Upload failed')
  })

  it('shows nothing for an aborted upload', async () => {
    const media = operations()
    let fail!: (error: unknown) => void
    media.upload.mockImplementationOnce(() => new Promise((_, reject) => { fail = reject }))
    const wrapper = await fixture(media)
    await choose(wrapper, png())
    wrapper.unmount(); mounted.splice(0)
    fail(new DOMException('Upload aborted', 'AbortError')); await flushPromises()
    expect((wrapper.vm as unknown as { uploadError: string }).uploadError).toBe('')
  })

  it('shows the server reason for an upload failure of any other kind', async () => {
    const media = operations()
    media.upload.mockRejectedValueOnce(new Error('host bug'))
    const wrapper = await fixture(media)
    await choose(wrapper, png()); await flushPromises()
    expect(wrapper.text()).toContain('Upload failed: the server returned an error.')
    expect(wrapper.find('progress').exists()).toBe(false)
  })

  it('shows nothing for an upload that fails after the dialog closed', async () => {
    const media = operations()
    let fail!: (error: unknown) => void
    media.upload.mockImplementationOnce(() => new Promise((_, reject) => { fail = reject }))
    const wrapper = await fixture(media)
    await choose(wrapper, png())
    const signal = media.upload.mock.calls[0]![1] as AbortSignal
    wrapper.unmount(); mounted.splice(0)
    expect(signal.aborted).toBe(true)
    // The rejection is not an AbortError, so only the aborted signal keeps it quiet.
    fail(new Error('connection reset')); await flushPromises()
    expect((wrapper.vm as unknown as { uploadError: string }).uploadError).toBe('')
  })

  it('clears a selection the filter hides', async () => {
    const wrapper = await fixture()
    await cards(wrapper)[3]!.trigger('click')
    expect(cards(wrapper)[3]!.attributes('title')).toBe('blog/gate.webp')
    await pill(wrapper, /^This post/).trigger('click')
    expect(insertButton(wrapper).attributes('disabled')).toBeDefined()
    await pill(wrapper, /^All media/).trigger('click')
    expect(cards(wrapper).every(card => card.attributes('aria-pressed') === 'false')).toBe(true)
  })

  it('accepts one image file of the supported types', async () => {
    const wrapper = await fixture()
    const input = wrapper.get('input[type="file"]')
    expect(input.attributes('accept')).toBe('image/png,image/jpeg,image/gif,image/webp,image/avif,image/svg+xml')
    expect(input.attributes('multiple')).toBeUndefined()
  })

  it('attaches mood-web to its <dialog>, closed by Escape but not the backdrop, focus on the search field', async () => {
    const wrapper = await fixture()
    const { target, options } = dialogCall(useDialog)
    expect(target.value).toBe(wrapper.get('dialog').element)
    expect(options()).toMatchObject({ closeOnBackdrop: false, initialFocus: wrapper.get('input[type="search"]').element })
  })

  it('aborts the list and a running upload when it closes', async () => {
    const media = operations()
    media.list.mockImplementationOnce(() => new Promise(() => {}))
    media.upload.mockImplementationOnce(() => new Promise(() => {}))
    const wrapper = await fixture(media)
    await choose(wrapper, png())
    const listed = media.list.mock.calls[0]![1] as AbortSignal, uploaded = media.upload.mock.calls[0]![1] as AbortSignal
    expect([listed.aborted, uploaded.aborted]).toEqual([false, false])
    wrapper.unmount(); mounted.splice(0)
    expect([listed.aborted, uploaded.aborted]).toEqual([true, true])
  })

  it('cuts long names and shows them in full on hover', async () => {
    const wrapper = await fixture()
    const card = cards(wrapper)[2]!
    expect(card.attributes('title')).toBe(LONG)
    expect(card.get('.image-name').text()).toBe(LONG.slice('blog/'.length))
    expect(card.get('img').attributes()).toMatchObject({ src: `/media/${LONG}`, alt: '', loading: 'lazy' })
    expect(cards(wrapper).map(item => item.get('.image-size').text())).toEqual(['2 kB', '1.5 MB', '2 kB', '2 kB', '2 kB'])
  })

  it('closes from Cancel, the close button and Escape', async () => {
    const wrapper = await fixture()
    await wrapper.findAll('button').find(button => button.text() === 'Cancel')!.trigger('click')
    await wrapper.get('button[aria-label="Close"]').trigger('click')
    dialogCall(useDialog).options().onRequestClose?.('escape')
    expect(wrapper.emitted('close')).toHaveLength(3)
    expect(wrapper.get('dialog').attributes('aria-labelledby')).toBe(wrapper.get('h2').attributes('id'))
    expect(wrapper.get('h2').text()).toBe('Insert image')
  })
})

describe('insert image dialog upload usage', () => {
  const GB = 1024 ** 3
  const figure = (used: number, scope: UploadUsageFigure['scope'] = 'account'): UploadUsageFigure => ({ scope, used, limit: 2 * GB })
  function withUsage(...results: (UploadUsageFigure | undefined | Promise<UploadUsageFigure | undefined>)[]) {
    const uploadUsage = vi.fn<(signal?: AbortSignal) => Promise<UploadUsageFigure | undefined>>()
    for (const result of results) uploadUsage.mockImplementationOnce(async () => result)
    return Object.assign(operations(), { uploadUsage })
  }
  const line = (wrapper: VueWrapper) => wrapper.find('.upload-usage')

  it('shows the account usage with a bar between the title and the pickbar', async () => {
    const wrapper = await fixture(withUsage(figure(2093796557)))
    expect(line(wrapper).text()).toBe('Your uploads: 1.9 GB of 2.0 GB')
    const bar = line(wrapper).get('[role="progressbar"]')
    expect(bar.attributes('aria-label')).toBe('Your uploads: 1.9 GB of 2.0 GB')
    expect(bar.attributes('aria-valuenow')).toBe('98')
    expect(bar.find('.bg-admin-warning').exists()).toBe(true)
    const order = [...wrapper.element.children].map(child => child.className)
    expect(order.indexOf('upload-usage')).toBe(order.indexOf('modal-heading') + 1)
    expect(order.indexOf('pickbar')).toBe(order.indexOf('upload-usage') + 1)
  })

  it('shows the site usage against the cap', async () => {
    const wrapper = await fixture(withUsage(figure(1.2 * GB, 'site')))
    expect(line(wrapper).text()).toBe('Site uploads: 1.2 GB of 2.0 GB')
    expect(line(wrapper).find('.bg-admin-warning').exists()).toBe(false)
  })

  it('shows no line when the host has no usage or no limit applies', async () => {
    expect(line(await fixture(operations())).exists()).toBe(false)
    const media = withUsage(undefined)
    expect(line(await fixture(media)).exists()).toBe(false)
    expect(media.uploadUsage).toHaveBeenCalledTimes(1)
  })

  it('hides the line when the usage cannot load', async () => {
    const media = withUsage(figure(GB))
    media.uploadUsage.mockImplementationOnce(async () => { throw new Error('offline') })
    const wrapper = await fixture(media)
    expect(line(wrapper).exists()).toBe(true)
    await choose(wrapper, png()); await flushPromises()
    expect(line(wrapper).exists()).toBe(false)
  })

  it('loads the usage again after a stored and after a refused upload', async () => {
    const media = withUsage(figure(GB), figure(1.5 * GB), figure(1.9 * GB))
    media.upload.mockResolvedValueOnce(image('blog/new.png'))
    media.upload.mockRejectedValueOnce(new MediaUploadError('over_limit', 'Could not upload new.png: your upload limit is reached.'))
    const wrapper = await fixture(media)
    expect(line(wrapper).text()).toBe('Your uploads: 1.0 GB of 2.0 GB')
    await choose(wrapper, png()); await flushPromises()
    expect(line(wrapper).text()).toBe('Your uploads: 1.5 GB of 2.0 GB')
    await choose(wrapper, png()); await flushPromises()
    expect(line(wrapper).text()).toBe('Your uploads: 1.9 GB of 2.0 GB')
    expect(wrapper.get('.dialog-banner').text()).toBe('Could not upload new.png: your upload limit is reached.')
    expect(media.uploadUsage).toHaveBeenCalledTimes(3)
  })

  it('ignores a load that finishes after a newer one', async () => {
    let finishFirst!: (value: UploadUsageFigure) => void
    const media = withUsage(new Promise<UploadUsageFigure>(resolve => { finishFirst = resolve }), figure(1.5 * GB))
    media.upload.mockResolvedValueOnce(image('blog/new.png'))
    const wrapper = await fixture(media)
    await choose(wrapper, png()); await flushPromises()
    expect(line(wrapper).text()).toBe('Your uploads: 1.5 GB of 2.0 GB')
    finishFirst(figure(GB)); await flushPromises()
    expect(line(wrapper).text()).toBe('Your uploads: 1.5 GB of 2.0 GB')
  })

  it('does not load the usage again when it closes during an upload', async () => {
    const media = withUsage(figure(GB))
    let fail!: (reason: unknown) => void
    media.upload.mockImplementationOnce(() => new Promise((_, reject) => { fail = reject }))
    const wrapper = await fixture(media)
    await choose(wrapper, png())
    expect(media.uploadUsage).toHaveBeenCalledTimes(1)
    const signal = media.upload.mock.calls[0]![1] as AbortSignal
    wrapper.unmount(); mounted.splice(0)
    fail(signal.reason); await flushPromises()
    expect(media.uploadUsage).toHaveBeenCalledTimes(1)
  })

  it('aborts the usage load when it closes', async () => {
    const media = withUsage(new Promise<undefined>(() => {}))
    const wrapper = await fixture(media)
    const signal = media.uploadUsage.mock.calls[0]![0] as AbortSignal
    expect(signal.aborted).toBe(false)
    wrapper.unmount(); mounted.splice(0)
    expect(signal.aborted).toBe(true)
  })
})
