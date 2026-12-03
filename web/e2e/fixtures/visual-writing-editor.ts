import { createApp, h, ref, shallowRef } from 'vue'
import '../../src/base.css'
import '../../src/styles/admin-tokens.css'
import 'virtual:uno.css'
import ManagedPostEditor from '../../src/components/editor/ManagedPostEditor.vue'
import { documentFixture, ids, postFixture } from '../../src/composables/visual-post/test-fixtures'
import { getPostDocument } from '../../src/api/post-documents'
import i18n from '../../src/i18n'
import { useAdminTheme } from '../../src/composables/useAdminTheme'
import type { SourceSnapshot } from '../../src/editor/visual/document-types'
import type { PostDocumentState } from '../../src/editor/visual/save-flight'
export type ManagedFixture = { snapshot(): SourceSnapshot | undefined; saved(): PostDocumentState | undefined; backEvents(): number; leave(): void; close(): Promise<void> }
const editor = ref<InstanceType<typeof ManagedPostEditor>>(), params = new URLSearchParams(location.search)
let initial = params.has('existing') ? postFixture(documentFixture('Hello world\r\n\r\n== A heading\n\nA paragraph with *bold* text.\n\n#custom[keep this exactly]')) : undefined
if (params.has('stored')) initial = await getPostDocument(ids.post)
if (params.has('published')) {
  // Published, with a saved draft that differs from the live post.
  initial = { ...postFixture(documentFixture('The draft text, not yet published.')), publishedRevision: '1', liveVersion: 1,
    status: { state: 'published', draftDiffers: true, liveChanged: false, scheduledFor: null, invalidPublishAt: null, draftSavedAt: Math.floor(Date.now() / 1000) - 120,
      live: { version: 1, publishedAt: Math.floor(Date.now() / 1000) - 86_400, publishedBy: { id: 7, name: 'Lea Sørensen' } } } }
  // The live post was changed outside the editor, to version 2.
  if (params.has('liveChanged')) {
    initial = { ...initial, liveVersion: 2, status: { ...initial.status, liveChanged: true, live: { version: 2, publishedAt: 1_794_492_240, publishedBy: null } } }
  }
}
if (params.has('body') && initial) initial.document.body = params.get('body')!
if (params.has('large') && initial) {
  const paragraph = 'The morning walk follows the harbour, passing quiet streets and familiar gardens. Take time to notice the changing light and the small details along the water. '
  initial.document.body = Array.from({ length: 650 }, () => paragraph).join('\n\n')
}
if (params.has('synced') && initial) {
  const csvUtf8 = 'City,Visits\nCopenhagen,12\n'
  const sha256 = Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256', new TextEncoder().encode(csvUtf8))), byte => byte.toString(16).padStart(2, '0')).join('')
  initial.document.body = `Table data\n\n#table(columns: 2, ..csv("/sakka-data/${ids.binding}.csv").flatten())`
  initial.document.tableSources = [{ version: 1, id: ids.binding, connectionId: ids.connection, connectionRevision: '1', resolution: 'linked',
    snapshot: { id: ids.snapshot, csvUtf8, sha256, fetchedAt: '2020-10-27T10:00:00Z' } }]
}
let backEvents = 0
useAdminTheme()
// Discarding restored changes opens the given saved draft, or a new draft, in a new editor, as the page does.
const opened = shallowRef(initial), draftSessionId = ref(ids.draft), editorKey = ref(0)
function restored(state: PostDocumentState | undefined) { opened.value = state; if (!state) draftSessionId.value = crypto.randomUUID(); editorKey.value++ }
const app = createApp({ setup() { return () => h(ManagedPostEditor, { key: editorKey.value, ref: editor, userId: '7', author: 'Lea Sørensen', space: 'blog', spaceName: 'Copenhagen', category: 'journal', categories: [{ slug: 'journal', name: 'Journal' }], defaultLicense: 'CC BY 4.0', draftSessionId: draftSessionId.value, initial: opened.value, onBack: () => { backEvents++ }, onRestored: restored }) } }).use(i18n)
app.mount('#app')
;(window as Window & { managedFixture: ManagedFixture }).managedFixture = { snapshot: () => editor.value?.owner?.snapshot.value, saved: () => editor.value?.owner?.saved.value, backEvents: () => backEvents,
  // Asks the editor whether the page may go, as the router does; the answer is not awaited, so a question it asks stays open.
  leave() { void editor.value?.canLeave() },
  async close() { await editor.value?.owner?.dispose(); app.unmount() } }