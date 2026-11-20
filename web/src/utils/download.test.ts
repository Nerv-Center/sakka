import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { REVOKE_AFTER_MS, downloadBlob } from './download'

const clicked: { href: string; download: string; attached: boolean }[] = []
let create: ReturnType<typeof vi.spyOn>, revoke: ReturnType<typeof vi.spyOn>

beforeEach(() => {
  vi.useFakeTimers()
  clicked.length = 0
  create = vi.spyOn(URL, 'createObjectURL').mockReturnValue('blob:download')
  revoke = vi.spyOn(URL, 'revokeObjectURL').mockImplementation(() => {})
  vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) {
    clicked.push({ href: this.href, download: this.download, attached: this.isConnected })
  })
})
afterEach(() => { vi.restoreAllMocks(); vi.useRealTimers() })

it('clicks a link to the blob under the file name and leaves no link in the page', () => {
  const blob = new Blob(['{}'], { type: 'application/json' })
  downloadBlob(blob, 'sakka-settings-2026-11-20.json')
  expect(create).toHaveBeenCalledExactlyOnceWith(blob)
  expect(clicked).toEqual([{ href: 'blob:download', download: 'sakka-settings-2026-11-20.json', attached: true }])
  expect(document.querySelector('a[download]')).toBeNull()
})

it('revokes the object URL once the browser has had time to read the blob', () => {
  downloadBlob(new Blob(['text']), 'post.typ')
  vi.advanceTimersByTime(REVOKE_AFTER_MS - 1)
  expect(revoke).not.toHaveBeenCalled()
  vi.advanceTimersByTime(1)
  expect(revoke).toHaveBeenCalledExactlyOnceWith('blob:download')
})

it('removes the link and revokes the object URL when the click throws', () => {
  vi.mocked(HTMLAnchorElement.prototype.click).mockImplementation(() => { throw new Error('blocked') })
  expect(() => downloadBlob(new Blob(['zip']), 'theme.zip')).toThrow('blocked')
  expect(document.querySelector('a[download]')).toBeNull()
  vi.advanceTimersByTime(REVOKE_AFTER_MS)
  expect(revoke).toHaveBeenCalledExactlyOnceWith('blob:download')
})
