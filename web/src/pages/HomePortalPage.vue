<script setup lang="ts">
import { getHomePortalEditor, getHomePortalCatalog, saveHomePortalDraft, publishHomePortal, getHomePortalPublication, previewHomePortal } from '@/api/home-portal'
import DocumentWorkspace from '@/components/page-editor/DocumentWorkspace.vue'
import type { EditorAdapter } from '@/components/page-editor/editor-adapter'

// The site home belongs to no space, so the slug the workspace passes back is ignored.
const adapter: EditorAdapter = {
  kind: 'home', slug: 'home',
  api: {
    get: () => getHomePortalEditor(),
    save: (_slug, draft, revision) => saveHomePortalDraft({ document: draft.document }, revision),
    publish: (_slug, revision, id) => publishHomePortal(revision, id),
    publication: id => getHomePortalPublication(id),
    preview: (_slug, draft, scripts) => previewHomePortal({ document: draft.document }, scripts),
  },
  async catalog() {
    const catalog = await getHomePortalCatalog()
    return { catalog, posts: catalog.posts, spaces: catalog.spaces, defaultTheme: catalog.theme }
  },
}
</script>

<template>
  <DocumentWorkspace :adapter="adapter" data-testid="home-portal" />
</template>
