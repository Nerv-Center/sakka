import { afterEach, describe, expect, it, vi } from 'vitest'
import { isModalDialogOpen } from './modal-dialog'

// happy-dom does not implement :modal, so each dialog states whether it
// matches; browsers answer it from how the dialog was opened.
function addDialog(state: 'closed' | 'open' | 'modal') {
  const dialog = document.createElement('dialog')
  document.body.append(dialog)
  if (state !== 'closed') dialog.setAttribute('open', '')
  vi.spyOn(dialog, 'matches').mockImplementation(selector => selector === ':modal' && state === 'modal')
  return dialog
}

afterEach(() => document.body.replaceChildren())

describe('isModalDialogOpen', () => {
  it('is false with no dialog in the document', () => {
    expect(isModalDialogOpen()).toBe(false)
  })

  it('is false for closed dialogs and dialogs opened without showModal', () => {
    addDialog('closed')
    addDialog('open')
    expect(isModalDialogOpen()).toBe(false)
  })

  it('is true while a modal dialog is open', () => {
    addDialog('open')
    addDialog('modal')
    expect(isModalDialogOpen()).toBe(true)
  })

  it('looks in the document it is given', () => {
    const other = document.implementation.createHTMLDocument('other')
    expect(isModalDialogOpen(other)).toBe(false)
    addDialog('modal')
    expect(isModalDialogOpen(other)).toBe(false)
    expect(isModalDialogOpen()).toBe(true)
  })
})
