<script setup lang="ts">
import { useI18n } from 'vue-i18n'

defineProps<{
  versionLabel: string
  canGoNewer: boolean
  canGoOlder: boolean
  restoring: boolean
  swapped: boolean
}>()

const emit = defineEmits<{
  'navigate': [delta: -1 | 1]
  'restore': []
  'swap': []
  'close': []
}>()

const { t } = useI18n()
</script>

<template>
  <div class="flex-1 flex flex-col overflow-hidden">
    <!-- Diff banner -->
    <div class="px-4 py-2 bg-admin-rail-bg border-b border-white/10 flex items-center gap-2 shrink-0 [--admin-focus-ring:var(--admin-rail-fg)]">
      <button
        class="text-admin-muted hover:text-white bg-transparent border-none cursor-pointer p-1 rounded hover:bg-white/10 transition-colors disabled:opacity-30 disabled:cursor-not-allowed"
        :disabled="!canGoNewer"
        @click="emit('navigate', -1)"
        :title="t('editor.diffBanner.newerVersion')"
      >
        <div class="i-carbon-chevron-up block text-sm"></div>
      </button>
      <button
        class="text-admin-muted hover:text-white bg-transparent border-none cursor-pointer p-1 rounded hover:bg-white/10 transition-colors disabled:opacity-30 disabled:cursor-not-allowed"
        :disabled="!canGoOlder"
        @click="emit('navigate', 1)"
        :title="t('editor.diffBanner.olderVersion')"
      >
        <div class="i-carbon-chevron-down block text-sm"></div>
      </button>

      <div class="text-sm text-admin-muted truncate flex-1">
        <span class="text-white font-medium">{{ versionLabel }}</span>
      </div>

      <button
        class="px-2.5 py-1 text-xs rounded-md bg-amber-500 text-white hover:bg-amber-600 transition-colors disabled:opacity-50 cursor-pointer border-none flex items-center gap-1"
        :disabled="restoring"
        @click="emit('restore')"
      >
        <div v-if="restoring" class="i-carbon-renew text-sm animate-spin"></div>
        {{ restoring ? t('editor.diffBanner.loading') : t('editor.diffBanner.loadThisVersion') }}
      </button>

      <button
        class="text-admin-muted hover:text-white bg-transparent border-none cursor-pointer p-1 rounded hover:bg-white/10 transition-colors"
        @click="emit('swap')"
        :title="t('editor.diffBanner.swapSides')"
      >
        <div class="i-carbon-arrows-horizontal block text-sm"></div>
      </button>

      <button
        class="text-admin-muted hover:text-white bg-transparent border-none cursor-pointer p-1 rounded hover:bg-white/10 transition-colors"
        @click="emit('close')"
        :title="t('editor.diffBanner.closeDiff')"
      >
        <div class="i-carbon-close block text-sm"></div>
      </button>
    </div>

    <!-- Side labels -->
    <div class="flex shrink-0 border-b border-white/10">
      <div class="flex-1 px-3 py-1 text-[11px] text-admin-muted bg-admin-rail-bg border-r border-white/10">{{ swapped ? t('editor.diffBanner.currentContent') : t('editor.diffBanner.oldVersion') }}</div>
      <div class="flex-1 px-3 py-1 text-[11px] text-admin-muted bg-admin-rail-bg">{{ swapped ? t('editor.diffBanner.oldVersion') : t('editor.diffBanner.currentContent') }}</div>
    </div>

    <!-- MergeView container (slot) -->
    <slot />
  </div>
</template>
