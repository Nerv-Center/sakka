<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { useEditorKind } from '@/composables/useEditorKind'
import { useEditorState } from '@/composables/useEditorState'
import { useCommandPalette } from '@/composables/useCommandPalette'
import OtherUserStatus from '@/components/OtherUserStatus.vue'
import { useOtherUser } from '@/composables/useOtherUser'
import { getMySpacePermission } from '@/api/client'

const props = defineProps<{
  space: string
  category: string
  slug: string
  savedAt: string
}>()

const emit = defineEmits<{
  navigate: [query: { space?: string; category?: string }]
  'navigate-space': []
}>()

const { t } = useI18n()
const { isNotesMode } = useEditorKind()
const { allSpaces } = useEditorState()
const { open: openPalette } = useCommandPalette()
const { windowClosed: otherUserWindowClosed } = useOtherUser()

/**
 * In notes mode, show the human-readable space name instead of the slug.
 * Falls back to the slug if the space is not found in allSpaces.
 */
const spaceCrumbLabel = computed(() => {
  if (!isNotesMode.value) return props.space
  const found = allSpaces.value.find(s => s.slug === props.space)
  return found?.name ?? props.space
})

function handleSpaceClick() {
  if (isNotesMode.value) {
    // Notes mode: clicking space navigates to the space root (new-note path)
    emit('navigate-space')
  } else {
    emit('navigate', { space: props.space })
  }
}

// Surface a "Manage" entry for a space-admin of the current space (their route
// to membership management — system admins use the full space editor instead).
const router = useRouter()
const canManage = ref(false)
watch(() => props.space, async (space) => {
  canManage.value = false
  if (!space) return
  try {
    const perm = await getMySpacePermission(space)
    canManage.value = perm.role === 'space-admin'
  } catch {
    canManage.value = false
  }
}, { immediate: true })

function goManage() {
  router.push(`/spaces/${props.space}/manage`)
}
</script>

<template>
  <header class="top-bar">
    <nav class="crumb" aria-label="Workspace path">
      <button
        v-if="space"
        data-testid="top-bar-crumb-space"
        class="crumb-seg"
        @click="handleSpaceClick"
      >{{ spaceCrumbLabel }}</button>
      <span v-if="space && category" class="crumb-sep" aria-hidden="true">/</span>
      <button
        v-if="category"
        data-testid="top-bar-crumb-category"
        class="crumb-seg"
        :class="{ 'crumb-noop': isNotesMode }"
        @click="!isNotesMode && emit('navigate', { space, category })"
      >{{ category }}</button>
      <span v-if="category && slug" class="crumb-sep" aria-hidden="true">/</span>
      <span v-if="slug" class="crumb-seg crumb-current" data-testid="top-bar-crumb-slug">{{ slug }}</span>
    </nav>

    <button
      v-if="canManage"
      type="button"
      class="manage-link"
      data-testid="top-bar-manage"
      @click="goManage"
    ><span class="i-carbon-user-multiple"></span> Manage</button>

    <div class="spacer"></div>

    <button
      type="button"
      class="search-wrap"
      data-testid="top-bar-search"
      :aria-label="t('editor.topBar.searchPlaceholder')"
      @click="openPalette"
    >
      <span class="i-carbon-search search-icon"></span>
      <span class="search-placeholder">{{ t('editor.topBar.searchPlaceholder') }}</span>
      <kbd class="search-kbd">Ctrl K</kbd>
    </button>

    <div class="spacer"></div>

    <OtherUserStatus v-if="otherUserWindowClosed" />
    <span v-if="savedAt" class="saved-at" data-testid="top-bar-saved-at">{{ savedAt }}</span>
  </header>
</template>

<style scoped>
.top-bar {
  background: var(--admin-surface);
  border-bottom: 1px solid var(--admin-border);
  padding: 6px 18px;
  display: flex;
  align-items: center;
  gap: 12px;
  font-family: ui-sans-serif, system-ui, sans-serif;
  font-size: 12px;
  height: 36px;
  flex-shrink: 0;
}
.crumb { display: flex; align-items: center; gap: 2px; }
.crumb-seg {
  font-family: 'JetBrains Mono', ui-monospace, monospace;
  font-size: 10px;
  color: var(--admin-muted);
  letter-spacing: 0.1em;
  text-transform: uppercase;
  background: transparent;
  border: none;
  padding: 2px 6px;
  border-radius: 3px;
  cursor: pointer;
}
.crumb-seg:hover { background: var(--admin-accent-soft); color: var(--admin-accent-text); }
.crumb-current { cursor: default; color: var(--admin-muted); }
.crumb-current:hover { background: transparent; color: var(--admin-muted); }
.crumb-noop { cursor: default; }
.crumb-noop:hover { background: transparent; color: var(--admin-muted); }
.crumb-sep { color: var(--admin-muted); font-family: 'JetBrains Mono', monospace; font-size: 12px; }
.manage-link {
  display: inline-flex; align-items: center; gap: 4px;
  font-size: 10px; letter-spacing: 0.06em; text-transform: uppercase;
  color: var(--admin-muted); background: transparent;
  border: 1px solid var(--admin-border); border-radius: 4px;
  padding: 2px 8px; cursor: pointer; font-family: ui-sans-serif, system-ui, sans-serif;
}
.manage-link:hover { background: var(--admin-accent-soft); color: var(--admin-accent-text); border-color: var(--admin-accent); }
.spacer { flex: 1; }
.search-wrap {
  display: flex; align-items: center; gap: 6px;
  background: var(--admin-accent-soft);
  border: 1px solid var(--admin-border);
  border-radius: 14px;
  padding: 3px 10px;
  max-width: 320px;
  flex: 0 1 320px;
  cursor: pointer;
  font: inherit;
  text-align: left;
  color: var(--admin-muted);
  transition: background 0.12s, border-color 0.12s;
}
.search-wrap:hover {
  background: var(--admin-accent-soft);
  border-color: var(--admin-accent);
  color: var(--admin-fg);
}
.search-icon { font-size: 11px; color: var(--admin-muted); }
.search-placeholder {
  flex: 1;
  font-size: 11px;
  color: var(--admin-muted);
}
.search-kbd {
  background: var(--admin-surface);
  border: 1px solid var(--admin-border);
  border-radius: 2px;
  padding: 0 4px;
  font-family: 'JetBrains Mono', monospace;
  font-size: 9px;
  color: var(--admin-muted);
}
.saved-at {
  font-style: italic;
  color: var(--admin-muted);
  font-size: 11px;
}
@media (max-width: 699px) {
  .top-bar { height: 44px; padding: 0 10px; gap: 6px; }
  .crumb { flex: 1; min-width: 0; }
  .crumb-seg { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; padding-inline: 2px; letter-spacing: 0.04em; }
  button.crumb-seg { min-height: 44px; }
  .crumb-sep { flex-shrink: 0; }
  .spacer, .manage-link, .saved-at, .search-placeholder, .search-kbd { display: none; }
  .search-wrap { flex: 0 0 44px; height: 44px; justify-content: center; border-color: transparent; background: transparent; }
  .search-icon { font-size: 16px; }
}
</style>
