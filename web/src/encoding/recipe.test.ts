import { describe, expect, it } from 'vitest'
import type { EncodingCatalog } from '@/api/types'
import {
  compatibleFilenames,
  editableParams,
  encodingLabel,
  paramLabel,
} from './recipe'

const catalog = {
  presets: [],
  templates: [],
  defaults: {},
  limits: {
    image_quality_min: 10,
    image_quality_max: 95,
    video_crf_min: 0,
    video_crf_max: 51,
    video_max_height: 8192,
    blender_max_frame: 10000,
    batch_max_files: 25,
  },
  input_extensions: {
    avif: ['jpg', 'jpeg', 'png'],
    jxl: ['jpg', 'jpeg', 'png'],
    video: ['mp4', 'mkv'],
    blender: ['blend'],
  },
} satisfies EncodingCatalog

describe('encoding recipe helpers', () => {
  it('uses server catalog extensions to separate compatible files', () => {
    expect(compatibleFilenames(['photo.JPG', 'space/movie.mkv', 'plain.svg'], 'avif', catalog)).toEqual({
      compatible: ['photo.JPG'],
      incompatible: ['space/movie.mkv', 'plain.svg'],
    })
  })

  it('omits reserved encoding metadata from generic parameter chips', () => {
    expect(editableParams({ crf: 23, av1: false, _encoding: { preset: { name: 'Web video' } } })).toEqual([
      ['crf', 23],
      ['av1', false],
    ])
  })

  it('names parameter chips with the labels of the recipe form', () => {
    expect(paramLabel('crf')).toBe('CRF')
    expect(paramLabel('max_height')).toBe('Maximum height')
    expect(paramLabel('av1')).toBe('Additional AV1 output')
    expect(paramLabel('frame')).toBe('Frame')
    expect(paramLabel('format')).toBe('Output format')
    expect(paramLabel('engine')).toBe('Render engine')
  })

  it('keeps the key for a parameter the recipe form has no label for', () => {
    expect(paramLabel('normalize')).toBe('normalize')
  })

  it('labels manual jobs by saved preset or as custom', () => {
    expect(encodingLabel({ _encoding: { preset: { name: 'Web video' } } })).toBe('Web video')
    expect(encodingLabel({ _encoding: { preset: null } })).toBe('Custom encode')
    expect(encodingLabel({ crf: 23 })).toBeNull()
  })
})
