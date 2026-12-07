import { describe, expect, it } from 'vitest'
import { emptyS3Fields, missingS3Fields } from './s3BackendFields'

const NONE_STORED = { hasAccessKey: false, hasSecretKey: false }

describe('missingS3Fields', () => {
  it('lists every required setting of an empty form, in the order the server checks them', () => {
    expect(missingS3Fields(emptyS3Fields(), NONE_STORED)).toEqual(['endpoint', 'bucket', 'accessKey', 'secretKey', 'publicUrl'])
  })

  it('never lists the region or path-style access', () => {
    const fields = { ...emptyS3Fields(), endpoint: 'https://s3.example', bucket: 'media', publicUrl: 'https://media.example', accessKey: 'a', secretKey: 's' }
    expect(missingS3Fields(fields, NONE_STORED)).toEqual([])
  })

  it('counts a blank key as set when that key is stored', () => {
    const fields = { ...emptyS3Fields(), endpoint: 'https://s3.example', bucket: 'media', publicUrl: 'https://media.example' }
    expect(missingS3Fields(fields, { hasAccessKey: true, hasSecretKey: false })).toEqual(['secretKey'])
    expect(missingS3Fields(fields, { hasAccessKey: true, hasSecretKey: true })).toEqual([])
  })

  it('treats a value of only spaces as blank', () => {
    const fields = { ...emptyS3Fields(), endpoint: '   ', bucket: 'media', publicUrl: 'https://media.example', accessKey: 'a', secretKey: 's' }
    expect(missingS3Fields(fields, NONE_STORED)).toEqual(['endpoint'])
  })
})
