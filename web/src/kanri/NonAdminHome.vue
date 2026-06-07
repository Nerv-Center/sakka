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
  <div class="bg-admin-bg text-admin-fg min-h-screen">
    <HomePanel @open-space="handleOpenSpace" />
  </div>
</template>
