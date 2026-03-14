import { describe, it, expect } from 'vitest'
import {
  fileExtension,
  classifyMedia,
  mediaIcon,
  isPreviewable,
} from './mediaTypes'

describe('fileExtension', () => {
  it('extracts lowercase extension from simple filename', () => {
    expect(fileExtension('photo.jpg')).toBe('jpg')
  })

  it('lowercases the extension', () => {
    expect(fileExtension('photo.JPG')).toBe('jpg')
    expect(fileExtension('document.PDF')).toBe('pdf')
  })

  it('returns the last extension for double-dotted names', () => {
    expect(fileExtension('archive.tar.gz')).toBe('gz')
  })

  it('returns empty string when there is no dot', () => {
    expect(fileExtension('README')).toBe('')
  })

  it('returns empty string for an empty filename', () => {
    expect(fileExtension('')).toBe('')
  })

  it('handles dot at the start (hidden files)', () => {
    expect(fileExtension('.gitignore')).toBe('gitignore')
  })

  it('handles filename ending with a dot', () => {
    expect(fileExtension('file.')).toBe('')
  })

  it('handles paths with directories', () => {
    expect(fileExtension('path/to/image.png')).toBe('png')
  })
})

describe('classifyMedia', () => {
  it.each([
    ['photo.jpg', 'image'],
    ['photo.jpeg', 'image'],
    ['icon.png', 'image'],
    ['animation.gif', 'image'],
    ['modern.webp', 'image'],
    ['vector.svg', 'image'],
    ['favicon.ico', 'image'],
    ['next-gen.avif', 'image'],
    ['bitmap.bmp', 'image'],
    ['scan.tiff', 'image'],
    ['scan.tif', 'image'],
  ] as const)('classifies %s as image', (filename, expected) => {
    expect(classifyMedia(filename)).toBe(expected)
  })

  it.each([
    ['clip.mp4', 'video'],
    ['clip.webm', 'video'],
    ['clip.ogv', 'video'],
    ['clip.mov', 'video'],
  ] as const)('classifies %s as video', (filename, expected) => {
    expect(classifyMedia(filename)).toBe(expected)
  })

  it.each([
    ['song.mp3', 'audio'],
    ['song.ogg', 'audio'],
    ['song.wav', 'audio'],
    ['song.flac', 'audio'],
    ['song.aac', 'audio'],
    ['song.m4a', 'audio'],
  ] as const)('classifies %s as audio', (filename, expected) => {
    expect(classifyMedia(filename)).toBe(expected)
  })

  it('classifies pdf as document', () => {
    expect(classifyMedia('paper.pdf')).toBe('document')
  })

  it.each([
    ['font.woff', 'font'],
    ['font.woff2', 'font'],
    ['font.ttf', 'font'],
    ['font.otf', 'font'],
    ['font.eot', 'font'],
  ] as const)('classifies %s as font', (filename, expected) => {
    expect(classifyMedia(filename)).toBe(expected)
  })

  it.each([
    ['backup.zip', 'archive'],
    ['backup.tar', 'archive'],
    ['backup.gz', 'archive'],
  ] as const)('classifies %s as archive', (filename, expected) => {
    expect(classifyMedia(filename)).toBe(expected)
  })

  it('classifies unknown extensions as other', () => {
    expect(classifyMedia('data.xyz')).toBe('other')
    expect(classifyMedia('script.sh')).toBe('other')
  })

  it('classifies files with no extension as other', () => {
    expect(classifyMedia('Makefile')).toBe('other')
  })

  it('is case-insensitive via fileExtension', () => {
    expect(classifyMedia('PHOTO.PNG')).toBe('image')
    expect(classifyMedia('video.MP4')).toBe('video')
  })
})

describe('mediaIcon', () => {
  it('returns correct icon for each category', () => {
    expect(mediaIcon('image')).toBe('i-carbon-image')
    expect(mediaIcon('video')).toBe('i-carbon-video')
    expect(mediaIcon('audio')).toBe('i-carbon-music')
    expect(mediaIcon('document')).toBe('i-carbon-document-pdf')
    expect(mediaIcon('font')).toBe('i-carbon-text-font')
    expect(mediaIcon('archive')).toBe('i-carbon-zip')
    expect(mediaIcon('other')).toBe('i-carbon-document')
  })
})

describe('isPreviewable', () => {
  it('returns true for images', () => {
    expect(isPreviewable('photo.jpg')).toBe(true)
    expect(isPreviewable('icon.svg')).toBe(true)
  })

  it('returns true for video', () => {
    expect(isPreviewable('clip.mp4')).toBe(true)
  })

  it('returns true for audio', () => {
    expect(isPreviewable('song.mp3')).toBe(true)
  })

  it('returns false for documents', () => {
    expect(isPreviewable('paper.pdf')).toBe(false)
  })

  it('returns false for fonts', () => {
    expect(isPreviewable('font.woff2')).toBe(false)
  })

  it('returns false for archives', () => {
    expect(isPreviewable('backup.zip')).toBe(false)
  })

  it('returns false for unknown types', () => {
    expect(isPreviewable('data.xyz')).toBe(false)
  })
})
