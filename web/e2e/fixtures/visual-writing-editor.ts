import { createApp, h, ref } from 'vue'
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
export type ManagedFixture = { snapshot(): SourceSnapshot | undefined; saved(): PostDocumentState | undefined; backEvents(): number }
const editor = ref<InstanceType<typeof ManagedPostEditor>>(), params = new URLSearchParams(location.search)
let initial = params.has('existing') ? postFixture(documentFixture('Hello world\r\n\r\n== A heading\n\nA paragraph with *bold* text.\n\n#custom[keep this exactly]')) : undefined
if (params.has('stored')) initial = await getPostDocument(ids.post)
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
createApp({ setup() { return () => h(ManagedPostEditor, { ref: editor, userId: '7', author: 'Lea Sørensen', space: 'blog', spaceName: 'Copenhagen', category: 'journal', categories: [{ slug: 'journal', name: 'Journal' }], draftSessionId: ids.draft, initial, onBack: () => { backEvents++ } }) } }).use(i18n).mount('#app')
;(window as Window & { managedFixture: ManagedFixture }).managedFixture = { snapshot: () => editor.value?.owner?.snapshot.value, saved: () => editor.value?.owner?.saved.value, backEvents: () => backEvents }