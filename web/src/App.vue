<script setup lang="ts">
import { computed, defineAsyncComponent, onMounted, onUnmounted } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import HybridShell from './kanri/HybridShell.vue'
import CommandPalette from './components/CommandPalette.vue'
import { useAuth } from './composables/useAuth'
import { useCommandPalette } from './composables/useCommandPalette'
import { useOtherUser, watchForOtherUser } from './composables/useOtherUser'
import { isModalDialogOpen } from './utils/modal-dialog'

// Loaded on demand: it brings the sign-in page's card styles and background
// effects, which no other first-load module needs.
const SignInCheckFailed = defineAsyncComponent(() => import('./components/auth/SignInCheckFailed.vue'))

const route = useRoute()
const { ensureLoaded, checkFailedOnPage } = useAuth()
const { paletteOpen, palettePosts, palettePostsLoading, paletteSpaces, open, close } = useCommandPalette()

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
const paletteAvailable = computed(() => !checkFailedOnPage.value && !isPublic.value && !isShellRoute.value)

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

// Another tab can sign in as somebody else while this one stays open.
const { windowOpen: otherUserWindowOpen, reloads, pageOpened, closeWindow } = useOtherUser()
const loadOtherUserDialog = () => import('./components/OtherUserDialog.vue')
// Without the window, the page's head says that another user is signed in.
const OtherUserDialog = defineAsyncComponent({ loader: loadOtherUserDialog, onError: (_error, _retry, fail) => { closeWindow(); fail() } })
const stopWatchingForOtherUser = watchForOtherUser()
const stopAfterEach = useRouter().afterEach((to, from, failure) => {
  if (!failure && to.path !== from.path) pageOpened()
})

onMounted(() => {
  // After a failed sign-in check the page shows SignInCheckFailed, whose Try
  // again button makes the next request.
  // The router has asked who is signed in already. Asking again could name
  // another user for a page that this one opened.
  if (!checkFailedOnPage.value) void ensureLoaded()
  // Loaded before it is needed: a tab left open during an update would ask for
  // a file that the server no longer has.
  loadOtherUserDialog().catch(() => {})
  document.addEventListener('keydown', handleGlobalKey)
})
onUnmounted(() => {
  document.removeEventListener('keydown', handleGlobalKey)
  stopAfterEach()
  stopWatchingForOtherUser()
})
</script>

<template>
  <SignInCheckFailed v-if="checkFailedOnPage" />
  <RouterView v-else-if="isPublic || isBare" :key="reloads" />
  <HybridShell v-else-if="isShellRoute" :key="reloads" />
  <!-- Defensive bare fallback: after BundleLayout's retirement every
       authenticated route is public, bare, or a shell route; this catches
       any stray uncategorised route without crashing. -->
  <RouterView v-else />

  <CommandPalette
    v-if="paletteAvailable && paletteOpen"
    :posts="palettePosts"
    :posts-loading="palettePostsLoading"
    :spaces="paletteSpaces"
    @close="close"
  />
  <OtherUserDialog v-if="otherUserWindowOpen" />
</template>
