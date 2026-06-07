<script setup lang="ts">
import { computed, onMounted, onUnmounted } from 'vue'
import { useRoute } from 'vue-router'
import BundleLayout from './layouts/BundleLayout.vue'
import HybridShell from './ng/HybridShell.vue'
import CommandPalette from './components/CommandPalette.vue'
import { useAuth } from './composables/useAuth'
import { useCommandPalette } from './composables/useCommandPalette'

const route = useRoute()
const { loadUser } = useAuth()
const { paletteOpen, palettePosts, paletteSpaces, toggle, close } = useCommandPalette()

const isPublic = computed(() => route.meta.public === true)
// Routes that take over the full viewport with their own chrome
// (no bundle sidebar). Used by the writing surface.
const isBare = computed(() => route.meta.bareLayout === true)
// Admin/CMS routes render inside the scope-primary shell; everything else
// (profile, contributor routes) still uses BundleLayout until the full cutover.
const isAdminShell = computed(() => route.path.startsWith('/admin'))
// Palette is admin chrome — render it everywhere EXCEPT public reader routes
// and /admin/* (the shell runs its own ⌘K launcher there).
const paletteAvailable = computed(() => !isPublic.value && !isAdminShell.value)

function handleGlobalKey(e: KeyboardEvent) {
  if (!paletteAvailable.value) return
  if ((e.ctrlKey || e.metaKey) && e.key === 'k') {
    e.preventDefault()
    toggle()
  }
}

onMounted(() => {
  loadUser()
  document.addEventListener('keydown', handleGlobalKey)
})
onUnmounted(() => {
  document.removeEventListener('keydown', handleGlobalKey)
})
</script>

<template>
  <RouterView v-if="isPublic || isBare" />
  <HybridShell v-else-if="isAdminShell" />
  <BundleLayout v-else />

  <CommandPalette
    v-if="paletteAvailable && paletteOpen"
    :posts="palettePosts"
    :spaces="paletteSpaces"
    @close="close"
  />
</template>
