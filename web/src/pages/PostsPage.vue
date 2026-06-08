<script setup lang="ts">
/**
 * /admin/posts — the house ("All posts") surface. Renders the scope-aware
 * PostsPanel with no space scope, so it shows the caller's cross-space
 * readable set with a Space filter. The same panel renders space-scoped at
 * /s/:space/posts (via SpaceView), so post management lives in one component.
 */
import PostsPanel from '@/kanri/panels/PostsPanel.vue'
</script>

<template>
  <PostsPanel :scope="null" />
</template>
