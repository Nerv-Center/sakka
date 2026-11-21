/** ManagedPostEditor: the paste preference it hands to the writing editor. */
import { afterEach, expect, it, vi } from 'vitest'
import { mountEditor } from './ManagedPostEditor.test-support'
// Loaded here, where the mocks below apply, before the helpers mount it.
import './ManagedPostEditor.vue'
vi.mock('../../composables/useAuth', async () => (await import('./ManagedPostEditor.test-support')).mocks.auth)
vi.mock('../../composables/useVisualPostDocument', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.visualDocument(await importOriginal()))
vi.mock('../../api/post-documents', async importOriginal => ({ ...await importOriginal<typeof import('../../api/post-documents')>(), ...(await import('./ManagedPostEditor.test-support')).api }))
vi.mock('../../composables/visual-post/preview', async () => (await import('./ManagedPostEditor.test-support')).mocks.preview)
vi.mock('../../composables/visual-post/refresh', async () => (await import('./ManagedPostEditor.test-support')).mocks.refresh)
vi.mock('../../api/client', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.client(await importOriginal()))

afterEach(() => { localStorage.removeItem('sakka-editor-paste-mode') })

it('passes the stored paste mode to the editor', async () => {
  localStorage.setItem('sakka-editor-paste-mode', 'plain')
  const { wrapper } = await mountEditor()
  const editor = wrapper.findComponent({ name: 'WritingEditor' })
  expect(editor.exists()).toBe(true)
  expect(editor.vm.$attrs['paste-mode']).toBe('plain')
})
