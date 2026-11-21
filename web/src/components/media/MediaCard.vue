<!-- Contents of one file's card in the media grid: thumbnail, badges, select checkbox and file info. -->
<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import type { AdminMediaEntry } from '@/api/types'
import { classifyMedia, mediaIcon, fileExtension } from '@/utils/mediaTypes'
import { formatSize, isImage, isSystemFile } from '@/components/media/media-file'

defineProps<{
  file: AdminMediaEntry
  selectMode: boolean
  bulkSelected: Set<string>
  hasMultipleBackends: boolean
  activeSpace: string
}>()

const emit = defineEmits<{
  toggleBulkSelect: [filename: string, event: Event]
  openUsage: []
}>()

const { t } = useI18n()
</script>

<template>
  <!-- Thumbnail area -->
  <div class="aspect-square bg-admin-surface flex items-center justify-center overflow-hidden relative">
    <template v-if="isImage(file.filename)">
      <img :src="file.url" :alt="file.filename" class="w-full h-full object-cover" loading="lazy" draggable="false">
    </template>
    <template v-else>
      <div class="flex flex-col items-center gap-1.5">
        <div :class="mediaIcon(classifyMedia(file.filename))" class="text-3xl text-admin-muted"></div>
      </div>
      <span class="absolute bottom-1.5 right-1.5 text-[10px] font-semibold uppercase px-1.5 py-0.5 rounded bg-black/50 text-white tracking-wide">
        .{{ fileExtension(file.filename) }}
      </span>
    </template>
    <span
      v-if="isSystemFile(file.filename)"
      class="absolute top-1.5 left-1.5 text-[9px] font-semibold uppercase px-1.5 py-0.5 rounded bg-amber-100 text-amber-700"
    >
      System
    </span>
    <!-- Private lock badge -->
    <div
      v-if="file.is_private"
      class="absolute bottom-1.5 left-1.5 w-5 h-5 flex items-center justify-center rounded bg-black/50 text-white"
      :title="t('media.private.lockTitle')"
      :aria-label="t('media.private.lockTitle')"
      data-testid="media-private-lock"
    >
      <div class="i-carbon-locked text-xs"></div>
    </div>
    <!-- Backend badge -->
    <span
      v-if="hasMultipleBackends && !selectMode"
      class="absolute top-1.5 right-1.5 text-[9px] font-semibold px-1.5 py-0.5 rounded"
      :class="file.backend === 'local'
        ? 'bg-green-500/15 text-green-700'
        : 'bg-amber-500/15 text-amber-700'"
    >
      {{ file.backend }}
    </span>
    <!-- Select mode checkbox -->
    <div
      v-if="selectMode"
      class="absolute top-1.5 right-1.5 z-10 w-5 h-5 rounded flex items-center justify-center cursor-pointer shadow"
      :class="bulkSelected.has(file.filename)
        ? 'bg-admin-accent text-admin-accent-fg'
        : 'bg-admin-surface/90 border border-admin-border'"
      @click.stop="emit('toggleBulkSelect', file.filename, $event)"
    >
      <span v-if="bulkSelected.has(file.filename)" class="text-[11px] font-bold leading-none">&#10003;</span>
    </div>
  </div>
  <!-- Info -->
  <div class="p-2.5">
    <div class="text-xs font-medium text-admin-fg truncate">{{ file.filename.includes('/') ? file.filename.split('/').pop() : file.filename }}</div>
    <div class="flex items-center gap-1.5 text-[10px] text-admin-muted">
      <span>{{ formatSize(file.size) }}</span>
      <span
        v-if="activeSpace === 'all' && file.filename.includes('/') && !isSystemFile(file.filename)"
        class="px-1 py-0.5 rounded bg-admin-surface text-admin-muted text-[9px] font-medium"
      >{{ file.filename.split('/')[0] }}</span>
    </div>
    <div v-if="file.used_in" class="media-used" data-testid="media-used">
      <span v-if="file.used_in.count === 0" class="media-used-none">{{ t('media.usage.notUsed') }}</span>
      <template v-else-if="file.used_in.count <= 2">
        <div class="media-used-head">{{ t('media.usage.usedIn') }}</div>
        <RouterLink
          v-for="p in file.used_in.posts.slice(0, 2)"
          :key="`${p.space}/${p.category}/${p.slug}`"
          :to="`/write/${p.space}/${p.category}/${p.slug}`"
          :title="p.title"
          @click.stop
        >{{ p.title }}</RouterLink>
      </template>
      <button v-else type="button" class="media-used-count" @click.stop="emit('openUsage')">
        {{ t('media.usage.usedInCount', { n: file.used_in.count }) }}
      </button>
    </div>
  </div>
</template>

<style scoped>
.media-used { margin-top: 8px; padding-top: 8px; border-top: 1px solid var(--admin-border); font-size: 11px; }
.media-used-head { margin-bottom: 2px; font-size: 10px; color: var(--admin-muted); }
.media-used-none { color: var(--admin-muted); }
.media-used a { display: block; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; line-height: 1.6; color: var(--admin-accent); text-decoration: none; }
.media-used a:hover, .media-used-count:hover { text-decoration: underline; }
.media-used-count { display: block; padding: 0; border: 0; background: none; font: inherit; line-height: 1.6; text-align: left; color: var(--admin-accent); cursor: pointer; }
@media (max-width: 700px) { .media-used-count { display: flex; align-items: center; min-height: 44px; } }
</style>
