import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { createRouter, createWebHistory, RouterView } from 'vue-router'
import { defineComponent, h } from 'vue'
import en from '@/i18n/locales/en.json'
import { HttpError } from '@/api/http-error'
import { newNoteRoute, noteRoute } from '@/utils/note-paths'
import { usePostEditor } from './usePostEditor'

const { getPost, createCategory } = vi.hoisted(() => ({ getPost: vi.fn(), createCategory: vi.fn() }))
vi.mock('@/api/client', async importOriginal => ({
  ...await importOriginal<typeof import('@/api/client')>(),
  getPost, createCategory,
  listSpaces: async () => [{ slug: 'notes', name: 'Notes', space_type: 'notes' }],
  listCategories: async () => [], listTags: async () => [], listPostsLight: async () => [], listPosts: async () => [], listLibModules: async () => [],
  getPostHistory: async () => [], getSettings: async () => null, getMySpacePermission: async () => ({ can_write: true }),
}))
enableAutoUnmount(afterEach)
beforeEach(() => {
  localStorage.clear()
  createCategory.mockReset()
  getPost.mockReset().mockRejectedValue(new HttpError('Post not found', 404))
})

async function open(target: Parameters<ReturnType<typeof createRouter>['push']>[0]) {
  const missing = vi.fn()
  let editor!: ReturnType<typeof usePostEditor>
  const Editor = defineComponent({ setup() { editor = usePostEditor(missing); return () => h('div') } })
  const router = createRouter({ history: createWebHistory(), routes: [{ path: '/', component: { render: () => null } }, { path: '/write/:space/:category/:slug', component: Editor }] })
  await router.push('/'); await router.push(target)
  mount(RouterView, { global: { plugins: [router, createI18n({ legacy: false, locale: 'en', messages: { en } })] } })
  await flushPromises()
  return { missing, editor }
}

it('says that a post is not found instead of starting a new note', async () => {
  const { missing, editor } = await open(noteRoute('notes', 'ideas', 'hidden'))
  expect(missing.mock.calls).toEqual([['Post not found']])
  expect([editor.title.value, editor.canSave.value]).toEqual(['', false])
  expect(createCategory).not.toHaveBeenCalled()
})

it('starts a new note for a missing daily note that was asked for', async () => {
  const { missing, editor } = await open(newNoteRoute('notes', 'daily', '2026-05-21'))
  expect(missing).not.toHaveBeenCalled()
  expect([editor.title.value, editor.effectiveSlug.value]).toEqual(['May 21, 2026', '2026-05-21'])
  expect(createCategory).toHaveBeenCalledExactlyOnceWith('notes', { name: 'Daily' })
})
