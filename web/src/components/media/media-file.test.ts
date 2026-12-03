import { describe, expect, it } from 'vitest'
import { formatSize, formatSizeDown } from './media-file'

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

describe('formatSizeDown', () => {
  it('cuts the figure to one decimal instead of rounding it', () => {
    expect(formatSizeDown(2093796557)).toBe('1.9 GB')
    expect(formatSizeDown(2147483648)).toBe('2.0 GB')
    expect(formatSizeDown(1280)).toBe('1.2 KB')
    expect(formatSizeDown(1023)).toBe('1023 B')
  })

  it('uses the units and thresholds of formatSize', () => {
    expect(formatSizeDown(1024)).toBe('1.0 KB')
    expect(formatSizeDown(1024 * 1024 - 1)).toBe('1023.9 KB')
    expect(formatSizeDown(1024 * 1024)).toBe('1.0 MB')
    expect(formatSizeDown(1024 ** 3 - 1)).toBe('1023.9 MB')
    expect(formatSizeDown(1024 ** 3)).toBe('1.0 GB')
  })
})
