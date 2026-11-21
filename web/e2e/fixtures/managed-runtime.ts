// Test-only mount: authenticated identity and saved documents come from real HTTP.
import { createApp, h, ref } from 'vue'
import '../../src/base.css'
import '../../src/styles/admin-tokens.css'
import 'virtual:uno.css'
import ManagedPostEditor from '../../src/components/editor/ManagedPostEditor.vue'
import { useAdminTheme } from '../../src/composables/useAdminTheme'
const runtime = await fetch('/runtime.json').then(response => response.json())
const initial = await fetch(`/api/post-documents/${runtime.postId}`).then(response => { if (!response.ok) throw new Error(`Load failed ${response.status}`); return response.json() })
const editor = ref<InstanceType<typeof ManagedPostEditor>>()
let backEvents = 0
useAdminTheme()
createApp({ setup() { return () => h(ManagedPostEditor, { ref: editor, userId: String(runtime.userId), author: 'Runtime Writer', space: 'example', spaceName: 'Example', category: 'general', categories: [{ slug: 'general', name: 'General' }], defaultLicense: 'CC BY 4.0', draftSessionId: runtime.draftSessionId, initial, onBack: () => { backEvents++ } }) } }).mount('#app')
Object.assign(window, { managedRuntime: { snapshot: () => editor.value?.owner?.snapshot.value, saved: () => editor.value?.owner?.saved.value, backEvents: () => backEvents } })
