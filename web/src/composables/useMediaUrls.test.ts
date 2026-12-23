import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import type { MediaEntry } from '@/api/types'

const { listMedia } = vi.hoisted(() => ({ listMedia: vi.fn<() => Promise<MediaEntry[]>>() }))
vi.mock('@/api/media', () => ({ listMedia }))

const SIGNED = 'https://s3.example/bucket/vault/a.png?X-Amz-Expires=3600&X-Amz-Signature=abc'
const file = (name: string, url: string) => ({ name, url, size: 1 }) as MediaEntry

let media: typeof import('./useMediaUrls')
beforeEach(async () => {
  vi.resetModules()
  listMedia.mockReset()
  media = await import('./useMediaUrls')
})
afterEach(() => { vi.useRealTimers(); vi.restoreAllMocks() })

describe('mediaDisplayUrl', () => {
  it('uses /media for a file it knows nothing about and keeps other addresses', () => {
    expect(media.mediaDisplayUrl('photo.jpg')).toBe('/media/photo.jpg')
    expect(media.mediaDisplayUrl('media/photo.jpg')).toBe('/media/photo.jpg')
    expect(media.mediaDisplayUrl('/media/example/photo.jpg')).toBe('/media/example/photo.jpg')
    expect(media.mediaDisplayUrl('/photo.jpg')).toBe('/photo.jpg')
    expect(media.mediaDisplayUrl('https://cdn.example.com/foo.jpg')).toBe('https://cdn.example.com/foo.jpg')
  })

  it('uses the listed address of a stored name', () => {
    media.rememberMediaUrls([file('vault/a.png', SIGNED)])
    expect(media.mediaDisplayUrl('vault/a.png')).toBe(SIGNED)
    expect(media.mediaDisplayUrl('/media/vault/a.png')).toBe(SIGNED)
  })
})

describe('mediaStylesheetUrl', () => {
  it('keeps the public address of a file on S3 and never a signed one', () => {
    media.rememberMediaUrls([file('vault/a.png', SIGNED), file('b.png', 'https://cdn.example/b.png')])
    expect(media.mediaStylesheetUrl('/media/vault/a.png')).toBe('/media/vault/a.png')
    expect(media.mediaStylesheetUrl('/media/b.png')).toBe('https://cdn.example/b.png')
    expect(media.mediaStylesheetUrl('/media/c.png')).toBe('/media/c.png')
  })
})

describe('MediaImage', () => {
  it('shows a stored S3 file with the address from the media list once /media does not serve it', async () => {
    listMedia.mockResolvedValue([file('vault/a.png', SIGNED)])
    const { default: MediaImage } = await import('@/components/ui/MediaImage.vue')
    const w = mount(MediaImage, { props: { src: '/media/vault/a.png' }, attrs: { alt: 'Cover', class: 'thumb' } })
    expect(w.attributes()).toMatchObject({ src: '/media/vault/a.png', alt: 'Cover', class: 'thumb' })
    expect(listMedia).not.toHaveBeenCalled()
    await w.trigger('error')
    await flushPromises()
    expect(w.attributes('src')).toBe(SIGNED)
    w.unmount()
  })
})

describe('reloadMediaUrls', () => {
  it('reads the list once for many pictures, and again only after a while', async () => {
    vi.useFakeTimers()
    listMedia.mockResolvedValue([])
    await Promise.all([media.reloadMediaUrls('a.png'), media.reloadMediaUrls('b.png')])
    expect(listMedia).toHaveBeenCalledTimes(1)
    await vi.advanceTimersByTimeAsync(60_000)
    expect(listMedia).toHaveBeenCalledTimes(1)
    await media.reloadMediaUrls('a.png')
    expect(listMedia).toHaveBeenCalledTimes(2)
  })

  it('reads once more for pictures that fail soon after a reading', async () => {
    vi.useFakeTimers()
    listMedia.mockResolvedValue([])
    await media.reloadMediaUrls('a.png')
    await vi.advanceTimersByTimeAsync(10_000)
    await Promise.all([media.reloadMediaUrls('b.png'), media.reloadMediaUrls('c.png')])
    await vi.advanceTimersByTimeAsync(19_999)
    expect(listMedia).toHaveBeenCalledTimes(1)
    listMedia.mockResolvedValue([file('b.png', SIGNED)])
    await vi.advanceTimersByTimeAsync(1)
    expect(listMedia).toHaveBeenCalledTimes(2)
    expect(media.mediaDisplayUrl('b.png')).toBe(SIGNED)
  })

  it('stops reading for a picture that never loads', async () => {
    vi.useFakeTimers()
    listMedia.mockImplementation(async () => {
      setTimeout(() => void media.reloadMediaUrls('gone.png'), 1_000)
      return []
    })
    await media.reloadMediaUrls('gone.png')
    await vi.advanceTimersByTimeAsync(300_000)
    expect(listMedia).toHaveBeenCalledTimes(2)
  })

  it('keeps the known addresses when the list cannot be read', async () => {
    vi.spyOn(console, 'warn').mockImplementation(() => {})
    media.rememberMediaUrls([file('vault/a.png', SIGNED)])
    listMedia.mockRejectedValue(new Error('offline'))
    await media.reloadMediaUrls('vault/a.png')
    expect(media.mediaDisplayUrl('vault/a.png')).toBe(SIGNED)
  })
})
