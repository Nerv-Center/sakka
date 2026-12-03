import { describe, expect, it } from 'vitest'
import { formatSize } from './media-file'

describe('formatSize', () => {
  it('keeps bytes, KB and MB', () => {
    expect(formatSize(512)).toBe('512 B')
    expect(formatSize(2048)).toBe('2.0 KB')
    expect(formatSize(5 * 1024 * 1024)).toBe('5.0 MB')
    expect(formatSize(1023 * 1024 * 1024)).toBe('1023.0 MB')
  })

  it('shows GB from 1 GiB with one decimal', () => {
    expect(formatSize(2147483648)).toBe('2.0 GB')
    expect(formatSize(1288490189)).toBe('1.2 GB')
  })
})
