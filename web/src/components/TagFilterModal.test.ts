import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import TagFilterModal from './TagFilterModal.vue'

const OUTLINE = ['hover:ring-1', 'hover:ring-inset', 'hover:ring-current']

function mountModal() {
  return mount(TagFilterModal, {
    props: { allTags: [{ name: 'travel', count: 12 }, { name: 'drafts', count: 3 }, { name: 'kyoto', count: 5 }], includeTags: ['travel'], excludeTags: ['drafts'] },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { BaseModal: { template: '<div><slot /><slot name="footer" /></div>' } } },
  })
}
/** A row in the tag list; the chips under the list are not full-width buttons. */
const row = (w: ReturnType<typeof mountModal>, name: string) => w.findAll('button.w-full').find(b => b.text().includes(name))!

describe('TagFilterModal row hovers', () => {
  // Included and excluded rows keep their tint and text on hover and gain an outline in their text colour.
  it.each(['travel', 'drafts'])('outlines the selected %s row in its text colour on hover', name => {
    expect(row(mountModal(), name).classes()).toEqual(expect.arrayContaining(OUTLINE))
  })
})

describe('TagFilterModal unselected row hover', () => {
  // An unselected row takes the accent tint on hover, as the admin's other list rows do.
  it('fills an unselected row with the accent tint on hover', () => {
    const classes = row(mountModal(), 'kyoto').classes()
    expect(classes).toContain('hover:bg-admin-accent-soft')
    expect(classes).not.toContain('hover:bg-admin-surface')
  })
})
