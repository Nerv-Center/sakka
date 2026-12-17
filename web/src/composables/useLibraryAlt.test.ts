import { beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises } from '@vue/test-utils'
import { ref } from 'vue'
import { getMediaMetadata } from '@/api/media-metadata'
import { libraryDetails, rememberLibraryAlt, useLibraryAlt, useLibraryAltLookup } from './useLibraryAlt'

vi.mock('@/api/media-metadata', () => ({ getMediaMetadata: vi.fn() }))
const metadata = vi.mocked(getMediaMetadata)

// The cache lives for the session, so every test uses file names of its own.
beforeEach(() => { metadata.mockReset() })

describe('useLibraryAlt', () => {
  it('one_request_per_filename', async () => {
    metadata.mockResolvedValue({ alt_text: 'A cat on a mat', caption: null, can_edit: true })
    const first = useLibraryAlt(ref('/media/blog/once.png'))
    const second = useLibraryAlt(ref('media/blog/once.png'))
    const third = useLibraryAlt(ref('blog/once.png'))
    await flushPromises()
    expect(metadata).toHaveBeenCalledTimes(1)
    expect(metadata).toHaveBeenCalledWith('blog/once.png')
    expect([first.value, second.value, third.value]).toEqual(['A cat on a mat', 'A cat on a mat', 'A cat on a mat'])
  })

  it('external_url_makes_no_request', async () => {
    const http = useLibraryAlt(ref('http://example.com/a.png'))
    const https = useLibraryAlt(ref('https://example.com/a.png'))
    const empty = useLibraryAlt(ref(''))
    await flushPromises()
    expect(metadata).not.toHaveBeenCalled()
    expect([http.value, https.value, empty.value]).toEqual(['', '', ''])
  })

  it('failed_request_gives_empty', async () => {
    metadata.mockRejectedValue(new Error('offline'))
    const alt = useLibraryAlt(ref('blog/failed.png'))
    await flushPromises()
    expect(alt.value).toBe('')
  })

  it('failed_lookup_is_not_cached', async () => {
    metadata.mockRejectedValueOnce(new Error('offline'))
    const first = useLibraryAlt(ref('blog/retried.png'))
    await flushPromises()
    expect(first.value).toBe('')

    metadata.mockResolvedValueOnce({ alt_text: 'A tabby', caption: null, can_edit: true })
    const second = useLibraryAlt(ref('blog/retried.png'))
    await flushPromises()
    expect(metadata).toHaveBeenCalledTimes(2)
    expect(second.value).toBe('A tabby')
  })

  it('remembered_alt_replaces_cached_value', async () => {
    metadata.mockResolvedValue({ alt_text: 'Old text', caption: null, can_edit: true })
    const shown = useLibraryAlt(ref('blog/remembered.png'))
    const lookup = useLibraryAltLookup()
    expect(lookup('/media/blog/remembered.png')).toBe('')
    await flushPromises()
    expect(shown.value).toBe('Old text')
    expect(lookup('/media/blog/remembered.png')).toBe('Old text')

    rememberLibraryAlt('blog/remembered.png', 'New text')
    await flushPromises()
    expect(shown.value).toBe('New text')
    expect(lookup('/media/blog/remembered.png')).toBe('New text')
    // A later use reads the remembered text without asking again.
    const later = useLibraryAlt(ref('blog/remembered.png'))
    await flushPromises()
    expect(later.value).toBe('New text')
    expect(metadata).toHaveBeenCalledTimes(1)

    rememberLibraryAlt('blog/remembered.png', null)
    await flushPromises()
    expect(shown.value).toBe('')
  })

  it('follows a changed source and drops the previous text', async () => {
    metadata.mockImplementation(async name => ({ alt_text: name === 'blog/first.png' ? 'First' : null, can_edit: true }))
    const src = ref('blog/first.png')
    const alt = useLibraryAlt(src)
    await flushPromises()
    expect(alt.value).toBe('First')
    src.value = 'blog/second.png'
    await flushPromises()
    expect(alt.value).toBe('')
  })
})

describe('libraryDetails', () => {
  it('reads the alt text and caption fresh on every call', async () => {
    metadata.mockResolvedValue({ alt_text: 'Alt', caption: 'Caption', can_edit: true })
    expect(await libraryDetails('blog/fresh.png')).toEqual({ alt: 'Alt', caption: 'Caption' })
    expect(await libraryDetails('blog/fresh.png')).toEqual({ alt: 'Alt', caption: 'Caption' })
    expect(metadata).toHaveBeenCalledTimes(2)
  })

  it('gives empty strings for unset values and null for a failed request', async () => {
    metadata.mockResolvedValueOnce({ can_edit: false })
    expect(await libraryDetails('blog/unset.png')).toEqual({ alt: '', caption: '' })
    metadata.mockRejectedValueOnce(new Error('offline'))
    expect(await libraryDetails('blog/unset.png')).toBeNull()
  })
})
