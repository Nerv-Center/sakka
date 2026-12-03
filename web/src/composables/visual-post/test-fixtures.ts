import type { DocumentDraft } from '../../editor/visual/document-types'
import type { PostDocumentState } from '../../editor/visual/save-flight'
import { mergeRecoveryRecord, type RecoveryRecord, type RecoveryStorage } from '../../editor/visual/recovery'
export const ids = { draft: '11111111-1111-4111-8111-111111111111', post: '22222222-2222-4222-8222-222222222222', request: '33333333-3333-4333-8333-333333333333', binding: '44444444-4444-4444-8444-444444444444', connection: '55555555-5555-4555-8555-555555555555', snapshot: '66666666-6666-4666-8666-666666666666' }
export function documentFixture(body = 'Hello'): DocumentDraft {
  return { frontmatter: { raw: '---\n[post]\ntitle = "Title"\n# Keep this\ncustom = "untouched"\n---', bodySeparator: '\n' }, body,
    metadata: { title: 'Title', tags: [], summary: '', byline: '', draft: true, date: '', publishAt: null, visibility: 'public', sticky: false, parentCategory: null, parentSlug: null, license: null, cover: null }, tableSources: [] }
}
export function postFixture(document = documentFixture(), revision = '1'): PostDocumentState {
  return { postId: ids.post, location: { space: 'blog', category: 'journal', slug: 'a-story' }, document, draftRevision: revision, publishedRevision: null, schedule: null,
    status: { state: 'draft', scheduledFor: null, invalidPublishAt: null, draftDiffers: false, liveChanged: false, live: null, draftSavedAt: 0 }, liveVersion: null, addressFollowsTitle: false }
}
/** `records` lists what is stored; `clear` removes it all, as a sign-out in another tab does. */
export function memoryStorage(): RecoveryStorage & { records(): RecoveryRecord[]; clear(): void } {
  const records = new Map<string, RecoveryRecord>()
  return { async read(key) { return structuredClone(records.get(key)) }, async write(key, value, update) { const next = mergeRecoveryRecord(records.get(key), value, update); records.set(key, next); return structuredClone(next) },
    async rekey(from, to, value, update) { const next = mergeRecoveryRecord(records.get(from), value, update); records.set(to, next); records.delete(from); return structuredClone(next) },
    async removeIfRevision(key, revision) { if (records.get(key)?.snapshot.revision !== revision || records.get(key)?.pendingSave) return false; return records.delete(key) },
    records: () => [...records.values()].map(record => structuredClone(record)), clear: () => records.clear() }
}
export function deferred<T>() { let resolve!: (value: T) => void; let reject!: (reason: unknown) => void; const promise = new Promise<T>((yes, no) => { resolve = yes; reject = no }); return { promise, resolve, reject } }
