<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import type { SpaceInfo } from '@/api/types'
import { getSpacePageEditor, getSpacePageCatalog, saveSpacePage, publishSpacePage, getSpacePagePublication, previewSpacePage } from '@/api/space-pages'
import DocumentWorkspace from '@/components/page-editor/DocumentWorkspace.vue'
import type { EditorAdapter, EditorDraft } from '@/components/page-editor/editor-adapter'
import EmptyState from '@/components/ui/EmptyState.vue'
import { isForbidden } from '@/api/http-error'
import { usePageEditorI18n } from '@/composables/usePageEditorI18n'

const props = defineProps<{ scope: SpaceInfo; pageKey: string; canCustomize: boolean }>()
const emit = defineEmits<{ 'permission-denied': [] }>()
const { t } = usePageEditorI18n()
const opened = ref(props.canCustomize)
watch(() => props.canCustomize, allowed => { if (allowed) opened.value = true })
async function request<T>(operation: Promise<T>): Promise<T> {
  try { return await operation }
  catch (error) { if (isForbidden(error)) emit('permission-denied'); throw error }
}
function owned(draft: EditorDraft) {
  if (!('sidebar' in draft && 'slug' in draft)) throw new Error('Invalid supporting page draft')
  return draft
}
const adapter = computed<EditorAdapter>(() => ({
  kind: 'space-page', slug: props.pageKey, owner: props.scope, backPath: `/s/${encodeURIComponent(props.scope.slug)}/pages`,
  api: {
    get: key => request(getSpacePageEditor(props.scope.slug, key)),
    save: (key, draft, revision) => request(saveSpacePage(props.scope.slug, key, owned(draft), revision)),
    publish: (key, revision, id) => request(publishSpacePage(props.scope.slug, key, revision, id)),
    publication: id => request(getSpacePagePublication(props.scope.slug, props.pageKey, id)),
    preview: (key, draft, scripts) => request(previewSpacePage(props.scope.slug, key, owned(draft), scripts)),
  },
  async catalog() {
    const catalog = await request(getSpacePageCatalog(props.scope.slug, props.pageKey))
    return { catalog, posts: catalog.posts, spaces: catalog.spaces, defaultTheme: catalog.theme }
  },
}))
</script>

<template>
  <EmptyState v-if="scope.space_type !== 'blog'" icon="i-carbon-document-blank">{{ t('blogPagesOnly') }}</EmptyState>
  <EmptyState v-else-if="!opened" icon="i-carbon-locked">{{ t('customizationDenied') }}</EmptyState>
  <DocumentWorkspace v-else :key="`${scope.slug}:${pageKey}`" :adapter="adapter" :readonly="!canCustomize" />
</template>
