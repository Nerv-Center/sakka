import { describe, it, expect } from 'vitest'
import { matchParamContext, lookupParamValues } from './typstAutocomplete'

describe('matchParamContext', () => {
  it('matches spoiler style param', () => {
    expect(matchParamContext('#spoiler(style: "')).toEqual({
      funcName: 'spoiler', paramName: 'style', partial: '',
    })
  })

  it('matches with partial value typed', () => {
    expect(matchParamContext('#spoiler(style: "bl')).toEqual({
      funcName: 'spoiler', paramName: 'style', partial: 'bl',
    })
  })

  it('matches media fit param', () => {
    expect(matchParamContext('#media("photo.jpg", fit: "')).toEqual({
      funcName: 'media', paramName: 'fit', partial: '',
    })
  })

  it('matches carousel fit param', () => {
    expect(matchParamContext('#carousel(media("a.jpg"), fit: "co')).toEqual({
      funcName: 'carousel', paramName: 'fit', partial: 'co',
    })
  })

  it('matches with existing value to replace', () => {
    expect(matchParamContext('#spoiler(style: "blur')).toEqual({
      funcName: 'spoiler', paramName: 'style', partial: 'blur',
    })
  })

  it('returns null for non-param context', () => {
    expect(matchParamContext('#spoiler[')).toBeNull()
  })

  it('returns null for plain text', () => {
    expect(matchParamContext('hello world')).toBeNull()
  })

  it('returns null without opening quote', () => {
    expect(matchParamContext('#spoiler(style: blur')).toBeNull()
  })

  it('returns null after closing quote', () => {
    // Cursor is after the closing quote — no longer inside a string value
    expect(matchParamContext('#spoiler(style: "blur"')).toBeNull()
  })
})

describe('lookupParamValues', () => {
  it('returns spoiler style values', () => {
    expect(lookupParamValues('spoiler', 'style')).toEqual([
      'blur', 'mosaic', 'censored', 'block', 'redacted',
    ])
  })

  it('returns media fit values', () => {
    expect(lookupParamValues('media', 'fit')).toEqual([
      'cover', 'contain', 'stretch', 'pixelated',
    ])
  })

  it('returns media scaling values', () => {
    expect(lookupParamValues('media', 'scaling')).toEqual(['pixelated'])
  })

  it('returns carousel fit values', () => {
    expect(lookupParamValues('carousel', 'fit')).toEqual([
      'cover', 'contain', 'stretch',
    ])
  })

  it('returns null for unknown function', () => {
    expect(lookupParamValues('nonexistent', 'style')).toBeNull()
  })

  it('returns null for unknown param', () => {
    expect(lookupParamValues('spoiler', 'nonexistent')).toBeNull()
  })

  it('returns null for known func but wrong param', () => {
    expect(lookupParamValues('spoiler', 'fit')).toBeNull()
  })
})
