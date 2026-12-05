import { describe, expect, it } from 'vitest'
import { documentStatusKey, type DocumentStatusInput } from './document-status'

const idle: DocumentStatusInput = {
  publicationUnknown: false, publicationAccepted: false, publicationFailed: false,
  dirty: false, publishedRevision: 3, revision: 3,
}

describe('documentStatusKey', () => {
  it('reads Unpublished changes when the saved draft is ahead of what visitors see', () => {
    expect(documentStatusKey({ ...idle, publishedRevision: 3, revision: 4 })).toBe('unpublishedChanges')
  })

  it('reads Published when visitors see the saved draft', () => {
    expect(documentStatusKey(idle)).toBe('published')
  })

  it('reads Unpublished when the document was never published', () => {
    expect(documentStatusKey({ ...idle, publishedRevision: null, revision: 4 })).toBe('unpublished')
  })

  it('reads Unsaved changes while edits are not saved, whatever is published', () => {
    expect(documentStatusKey({ ...idle, dirty: true })).toBe('unsaved')
    expect(documentStatusKey({ ...idle, dirty: true, publishedRevision: null })).toBe('unsaved')
  })

  it('puts a publication in doubt, in flight or failed before the draft state', () => {
    expect(documentStatusKey({ ...idle, dirty: true, publicationUnknown: true, publicationAccepted: true })).toBe('checkingPublication')
    expect(documentStatusKey({ ...idle, dirty: true, publicationAccepted: true, publicationFailed: true })).toBe('publishing')
    expect(documentStatusKey({ ...idle, dirty: true, publicationFailed: true })).toBe('publishFailed')
  })
})
