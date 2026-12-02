<script setup lang="ts">
import { computed, onMounted, onUnmounted } from 'vue'
import { useRoute } from 'vue-router'
import HybridShell from './kanri/HybridShell.vue'
import CommandPalette from './components/CommandPalette.vue'
import { useAuth } from './composables/useAuth'
import { useCommandPalette } from './composables/useCommandPalette'
import { isModalDialogOpen } from './utils/modal-dialog'

const route = useRoute()
const { loadUser } = useAuth()
const { paletteOpen, palettePosts, paletteSpaces, open, close } = useCommandPalette()

const isPublic = computed(() => route.meta.public === true)
// Routes that take over the full viewport with their own chrome
// (no bundle sidebar). Used by the writing surface.
const isBare = computed(() => route.meta.bareLayout === true)
// Routes that render inside the scope-primary shell (it has its own chrome + ⌘K).
// /admin/* is the site console; /s/* is the per-space view; /home is the
// non-admin house home; /profile + /setup-mfa + /settings/editor are account
// pages. All render in the shell (rail visible; tabs/sub-nav depend on level
// + role).
const isShellRoute = computed(() =>
  route.path.startsWith('/admin')
  || route.path.startsWith('/s/')
  || route.path === '/home'
  || route.path === '/profile'
  || route.path === '/setup-mfa'
  || route.path === '/settings/editor')
// Palette is admin chrome — render it everywhere EXCEPT public reader routes
// and shell routes (the shell runs its own ⌘K launcher there).
const paletteAvailable = computed(() => !isPublic.value && !isShellRoute.value)

function handleGlobalKey(e: KeyboardEvent) {
  if (!paletteAvailable.value || !((e.ctrlKey || e.metaKey) && e.key === 'k')) return
  // Ctrl+K closes the palette, a modal dialog itself; any other open modal
  // dialog keeps it from opening.
  if (paletteOpen.value) {
    e.preventDefault()
    close()
  } else if (!isModalDialogOpen()) {
    e.preventDefault()
    void open()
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
  <HybridShell v-else-if="isShellRoute" />
  <!-- Defensive bare fallback: after BundleLayout's retirement every
       authenticated route is public, bare, or a shell route; this catches
       any stray uncategorised route without crashing. -->
  <RouterView v-else />

  <CommandPalette
    v-if="paletteAvailable && paletteOpen"
    :posts="palettePosts"
    :spaces="paletteSpaces"
    @close="close"
  />
</template>
