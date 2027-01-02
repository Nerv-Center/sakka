import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { effectScope } from 'vue'
import { forgetTypedText, hasUnsavedWork, noteTyping, reportUnsavedWork, typedTextSaved } from './unsaved-work'

const type = (html: string, selector = 'input,textarea,[contenteditable]') => {
  document.body.insertAdjacentHTML('beforeend', html)
  const field = document.body.lastElementChild!.matches(selector) ? document.body.lastElementChild! : document.body.lastElementChild!.querySelector(selector)!
  field.dispatchEvent(new Event('input', { bubbles: true }))
  return field as HTMLInputElement
}
beforeEach(() => { forgetTypedText(); document.addEventListener('input', noteTyping, true) })
afterEach(() => { document.removeEventListener('input', noteTyping, true); document.body.innerHTML = ''; vi.restoreAllMocks() })

describe('typed text', () => {
  it.each([
    ['a text field', '<input value="text">'],
    ['a field of another type', '<input type="number" value="3">'],
    ['a text area', '<textarea>text</textarea>'],
    ['an editor', '<div contenteditable="true"><p>text</p></div>'],
  ])('counts in %s', (_name, html) => {
    expect(hasUnsavedWork()).toBe(false)
    type(html)
    expect(hasUnsavedWork()).toBe(true)
  })

  it.each([
    ['a search field', '<input type="search" value="text">'],
    ['a list that filters while typing', '<input role="combobox" value="text">'],
    ['a field marked as a search', '<input data-search value="text">'],
    ['the search panel of the code editor', '<div class="cm-panel"><input name="search" value="text"></div>'],
    ['a list to pick from', '<select><option>All</option></select>'],
    ['a checkbox', '<input type="checkbox">'],
  ])('does not count in %s', (_name, html) => {
    type(html, 'input,select')
    expect(hasUnsavedWork()).toBe(false)
  })

  it('is forgotten when another page opens', () => {
    type('<input value="text">')
    forgetTypedText()
    expect(hasUnsavedWork()).toBe(false)
  })

  it('is gone when its field was emptied or left the page', () => {
    const emptied = type('<input value="text">'), left = type('<input value="text">')
    left.remove()
    expect(hasUnsavedWork()).toBe(true)
    emptied.value = ''
    expect(hasUnsavedWork()).toBe(false)
  })

  it('is saved by a request sent after it, not by one sent before', () => {
    const now = vi.spyOn(performance, 'now')
    now.mockReturnValue(100)
    type('<input value="Garden club">')
    typedTextSaved(99, '{"name":"Garden club"}')
    expect(hasUnsavedWork()).toBe(true)
    typedTextSaved(101, '{"name":"Garden club"}')
    expect(hasUnsavedWork()).toBe(false)
  })

  it.each([
    ['as it is', 'Garden club', { name: 'Garden club' }],
    ['trimmed', ' Garden club ', { name: 'Garden club' }],
    ['as an address', 'Garden club', { slug: 'garden-club' }],
    ['split into tags', 'roses, tulips', { tags: ['roses', 'tulips'] }],
    ['inside a longer text', 'Garden club', { page: { title: 'x', body: 'See Garden club.' } }],
  ])('is saved by a request that holds it %s', (_name, text, body) => {
    type('<input>').value = text
    typedTextSaved(performance.now(), JSON.stringify(body))
    expect(hasUnsavedWork()).toBe(false)
  })

  it('made of digits only is saved by a request that holds it, as other text is', () => {
    type('<input type="password" value="48151623">')
    typedTextSaved(performance.now(), '{"public_contributions":true}')
    expect(hasUnsavedWork()).toBe(true)
    typedTextSaved(performance.now(), '{"new_password":"48151623"}')
    expect(hasUnsavedWork()).toBe(false)
  })

  it.each([
    ['another setting', JSON.stringify({ mode: 'dark' })],
    ['a deletion', undefined],
    ['a file', new FormData()],
  ])('is not saved by %s', (_name, body) => {
    type('<input value="Garden club">')
    typedTextSaved(performance.now(), body)
    expect(hasUnsavedWork()).toBe(true)
  })

  it.each([
    ['a number, which can be sent in another unit', '<input type="number" value="10">'],
    ['a number in a text field', '<input inputmode="numeric" value="10">'],
    ['a time, which can be sent for another time zone', '<input type="datetime-local" value="2027-01-01T10:00">'],
    ['an editor, whose text can be sent in another form', '<div contenteditable="true">text</div>'],
  ])('any change saves %s', (_name, html) => {
    type(html)
    typedTextSaved(performance.now(), JSON.stringify({ limit: 10485760 }))
    expect(hasUnsavedWork()).toBe(false)
  })
})

describe('a page that knows its unsaved changes', () => {
  it('is asked until it closes', () => {
    let dirty = false
    const page = effectScope()
    page.run(() => reportUnsavedWork(() => dirty))
    expect(hasUnsavedWork()).toBe(false)
    dirty = true
    expect(hasUnsavedWork()).toBe(true)
    page.stop()
    expect(hasUnsavedWork()).toBe(false)
  })
})
