<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import type { SpaceInfo } from '@/api/types'
import { getPortalEditor, getPortalCatalog, savePortalDraft, publishPortal, getPortalPublication, previewPortal } from '@/api/space-portals'
import DocumentWorkspace from '@/components/page-editor/DocumentWorkspace.vue'
import type { EditorAdapter } from '@/components/page-editor/editor-adapter'
import EmptyState from '@/components/ui/EmptyState.vue'
import { isForbidden } from '@/api/http-error'
import { useSettingAnchor } from '@/settings/useSettingAnchor'

const workspace = ref<InstanceType<typeof DocumentWorkspace> | null>(null)
const root = computed<HTMLElement | null>(() => workspace.value?.$el instanceof HTMLElement ? workspace.value.$el : null)
useSettingAnchor(root)

const props = withDefaults(defineProps<{ scope: SpaceInfo; canCustomize?: boolean }>(), { canCustomize: false })
const emit = defineEmits<{ 'permission-denied': [] }>()
const opened = ref(props.canCustomize)
watch(() => props.canCustomize, allowed => { if (allowed) opened.value = true })
async function request<T>(operation: Promise<T>): Promise<T> {
  try { return await operation }
  catch (error) { if (isForbidden(error)) emit('permission-denied'); throw error }
}
const { t } = useI18n()
const adapter = computed<EditorAdapter>(() => ({
  kind: 'space', slug: props.scope.slug,
  api: {
    get: space => request(getPortalEditor(space)),
    save: (space, draft, revision) => request(savePortalDraft(space, { document: draft.document }, revision)),
    publish: (space, revision, id) => request(publishPortal(space, revision, id)),
    publication: id => request(getPortalPublication(props.scope.slug, id)),
    preview: (space, draft, scripts) => request(previewPortal(space, { document: draft.document }, scripts)),
  },
  async catalog() {
    const catalog = await request(getPortalCatalog(props.scope.slug))
    return { catalog, posts: catalog.posts, spaces: catalog.spaces, defaultTheme: catalog.theme }
  },
}))
</script>

<template>
  <EmptyState v-if="scope.space_type !== 'blog'" icon="i-carbon-template" data-testid="portal-non-blog">
    <p>{{ t('kanri.panels.portalSurface.nonBlogExplanation', { spaceType: scope.space_type }) }}</p>
  </EmptyState>
  <!-- SpaceView mounts this surface only for space managers, so a closed
       Portal here means the instance turned customization off. -->
  <EmptyState v-else-if="!opened" icon="i-carbon-locked" data-testid="portal-locked"><p>{{ t('kanri.settings.customizationNotice.locked') }}</p></EmptyState>
  <DocumentWorkspace v-else ref="workspace" data-setting-id="sections" :key="scope.slug" :adapter="adapter" :readonly="!canCustomize" data-testid="space-portal" />
</template>
