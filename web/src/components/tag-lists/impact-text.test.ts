import { describe, expect, it } from 'vitest'
import { createI18n } from 'vue-i18n'
import base from '@/i18n/locales/en.json'
import tagLists from '@/i18n/locales/tag-lists.en.json'
import { listDeleteMessage, mergeMessage, tagDeleteMessage } from './impact-text'

const t = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en: { ...base, tagLists } } }).global.t

describe('tagDeleteMessage', () => {
  it('gives one sentence for the items and one for the implications', () => {
    expect(tagDeleteMessage(t, { visible_items: 18, other_items: 4, implications: 2 })).toEqual([
      '18 media items in spaces you can see and 4 in other spaces lose this tag.',
      '2 implications that name it are removed.',
    ])
  })

  it('leaves out every count that is zero', () => {
    expect(tagDeleteMessage(t, { visible_items: 1, other_items: 0, implications: 1 })).toEqual([
      '1 media item in spaces you can see loses this tag.',
      '1 implication that names it is removed.',
    ])
    expect(tagDeleteMessage(t, { visible_items: 0, other_items: 5, implications: 0 })).toEqual(['5 media items in other spaces lose this tag.'])
    expect(tagDeleteMessage(t, { visible_items: 0, other_items: 0, implications: 0 })).toEqual(['No media item carries this tag.'])
  })
})

describe('listDeleteMessage', () => {
  it('gives a sentence for the tags and items, one for the other spaces, and says it cannot be undone', () => {
    expect(listDeleteMessage(t, { tags: 412, visible_items: 180, other_items: 12, other_spaces: 2 })).toEqual([
      'Its 412 tags are removed from 180 media items in spaces you can see and 12 in other spaces.',
      '2 other spaces hold those media items.',
      'This cannot be undone.',
    ])
  })

  it('leaves out counts that are zero', () => {
    expect(listDeleteMessage(t, { tags: 1, visible_items: 96, other_items: 0, other_spaces: 0 })).toEqual([
      'Its 1 tag is removed from 96 media items in spaces you can see.',
      'This cannot be undone.',
    ])
    expect(listDeleteMessage(t, { tags: 3, visible_items: 0, other_items: 0, other_spaces: 0 })).toEqual(['Its 3 tags are removed.', 'This cannot be undone.'])
    expect(listDeleteMessage(t, { tags: 0, visible_items: 0, other_items: 0, other_spaces: 0 })).toEqual(['This cannot be undone.'])
  })
})

describe('mergeMessage', () => {
  it('says how many items move, how many of them are in other spaces, and the alias, with a verb in each sentence', () => {
    expect(mergeMessage(t, { visible_items: 37, other_items: 3, implications: 0 }, 'kitty', 'cat'))
      .toBe('40 media items move to "cat", 3 of them in other spaces. "kitty" becomes an alias of "cat".')
    expect(mergeMessage(t, { visible_items: 1, other_items: 0, implications: 0 }, 'kitty', 'cat'))
      .toBe('1 media item moves to "cat". "kitty" becomes an alias of "cat".')
    expect(mergeMessage(t, { visible_items: 0, other_items: 0, implications: 0 }, 'kitty', 'cat'))
      .toBe('"kitty" becomes an alias of "cat".')
  })
})
