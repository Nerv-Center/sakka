<script setup lang="ts">
/**
 * /admin/users — the house ("Users") surface. Renders the scope-aware
 * MembersSurface with no space scope, so it shows the global account roster
 * (delegated to UsersPage). The same surface renders space-scoped at
 * /s/:space/admin/members (via SpaceView), so membership management lives in
 * one component. Mirrors PostsPage → PostsPanel.
 */
import MembersSurface from '@/kanri/panels/MembersSurface.vue'
</script>

<template>
  <MembersSurface :scope="null" />
</template>
