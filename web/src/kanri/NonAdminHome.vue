<script setup lang="ts">
import { useRouter } from 'vue-router'
import HomePanel from './panels/HomePanel.vue'
import { spaceViewPath } from './shell-nav-map'

const router = useRouter()

function handleOpenSpace(slug: string) {
  router.push(spaceViewPath(slug, 'overview'))
}
</script>

<template>
  <!-- Renders inside the shell surface (HybridShell provides bg + scroll). -->
  <HomePanel @open-space="handleOpenSpace" />
</template>
