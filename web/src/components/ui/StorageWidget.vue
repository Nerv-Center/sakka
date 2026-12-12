<script setup lang="ts">
// theme-palette-file: storage-breakdown chart segments are a categorical
// colour palette (Media / Posts / Images), not UI accents.
import { ref, computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { StatsResponse } from '@/api/types'
import { formatSize as formatUploadSize, formatSizeDown } from '@/components/media/media-file'

const { t } = useI18n()

const props = withDefaults(defineProps<{
  stats: StatsResponse
  /** sm = compact legend only, md = toggles + rows, lg = stats row + 2-col */
  size?: 'sm' | 'md' | 'lg'
  /** Persist toggle key prefix in localStorage (avoids collisions) */
  storageKey?: string
}>(), {
  size: 'md',
  storageKey: 'sakka-storage',
})

// --- Toggles ---
const sizeMode = ref<'total' | 'current'>(
  (localStorage.getItem(`${props.storageKey}-size`) as 'total' | 'current') || 'total'
)
const groupMode = ref<'location' | 'type'>(
  (localStorage.getItem(`${props.storageKey}-group`) as 'location' | 'type') || 'location'
)
const activeFilter = ref<string | null>(null)

function setSizeMode(mode: 'total' | 'current') {
  sizeMode.value = mode
  localStorage.setItem(`${props.storageKey}-size`, mode)
}
function setGroupMode(mode: 'location' | 'type') {
  groupMode.value = mode
  activeFilter.value = null
  localStorage.setItem(`${props.storageKey}-group`, mode)
}
function toggleFilter(label: string) {
  activeFilter.value = activeFilter.value === label ? null : label
}

// --- Computed ---
function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`
}

/** A size the server could not read (null) is labelled, never shown as 0 B. */
function sizeLabel(bytes: number | null): string {
  return bytes === null ? t('ui.storageWidget.notMeasured') : formatSize(bytes)
}

function barWidth(seg: Segment): string {
  return seg.bytes === null ? '0%' : `${Math.max(seg.pct, 0.5)}%`
}

/** Free space on the volume; null when the server could not read it. */
const diskFree = computed(() => props.stats.disk.disk_free ?? null)

/** Used plus free space; null when free space is unknown. */
const capacity = computed(() => {
  const d = props.stats.disk
  return diskFree.value === null ? null : d.total_bytes + diskFree.value
})

const usedBytes = computed(() => {
  const d = props.stats.disk
  return sizeMode.value === 'current' ? (d.media_bytes ?? 0) + (d.content_bytes ?? 0) : d.total_bytes
})

const usedPct = computed(() => {
  if (!capacity.value) return 0
  return Math.min(100, usedBytes.value / capacity.value * 100)
})

/** The site upload cap; null when none is set. Only the md widget shows
 *  the cap: lg has no header to label its bar, and the sm legend names
 *  the disk segments, so both keep the disk display. */
const uploadCap = computed(() => (props.size === 'md' ? props.stats.disk.upload_cap_bytes || null : null))

/** Uploads as a share of the cap; above 100 once uploads pass the cap. */
const uploadPct = computed(() =>
  uploadCap.value === null ? 0 : props.stats.disk.upload_bytes / uploadCap.value * 100)
/** The bar and its aria value stop at full. */
const uploadBarPct = computed(() => Math.min(100, uploadPct.value))

/** A cap does not stop content, build output or the database filling the disk, so warn on the higher figure. */
const warning = computed(() => {
  const pct = uploadCap.value === null ? usedPct.value : Math.max(usedPct.value, uploadPct.value)
  if (pct >= 95) return 'critical'
  if (pct >= 80) return 'warning'
  return 'ok'
})

interface Segment { label: string; bytes: number | null; pct: number; color: string }

const segments = computed<Segment[]>(() => {
  const d = props.stats.disk
  const x = props.stats.media_types
  const total = usedBytes.value || 1
  // A size the server could not read (null) gets no share of the bar.
  const seg = (label: string, bytes: number | null | undefined, color: string): Segment =>
    ({ label, bytes: bytes ?? null, pct: (bytes ?? 0) / total * 100, color })
  // Generated files: the build output plus the image variants in the media folder.
  const build = d.output_bytes == null ? null : d.output_bytes + (d.media_derived_bytes ?? 0)

  if (groupMode.value === 'location') {
    if (sizeMode.value === 'current') {
      return [
        seg(t('ui.storageWidget.segments.media'), d.media_bytes, 'bg-indigo-500'),
        seg(t('ui.storageWidget.segments.content'), d.content_bytes, 'bg-emerald-500'),
      ]
    }
    return [
      seg(t('ui.storageWidget.segments.media'), d.media_bytes, 'bg-indigo-500'),
      seg(t('ui.storageWidget.segments.content'), d.content_bytes, 'bg-emerald-500'),
      seg(t('ui.storageWidget.segments.build'), build, 'bg-amber-500'),
      seg(t('ui.storageWidget.segments.database'), d.db_bytes, 'bg-gray-400'),
    ]
  }

  const segs: Segment[] = [
    seg(t('ui.storageWidget.segments.images'), x.images, 'bg-indigo-400'),
    seg(t('ui.storageWidget.segments.video'), x.video, 'bg-pink-400'),
    seg(t('ui.storageWidget.segments.audio'), x.audio, 'bg-emerald-400'),
    seg(t('ui.storageWidget.segments.other'), x.other, 'bg-gray-300'),
    seg(t('ui.storageWidget.segments.posts'), d.content_bytes, 'bg-blue-400'),
  ]
  if (sizeMode.value === 'total') {
    segs.push(
      seg(t('ui.storageWidget.segments.build'), build, 'bg-amber-400'),
      seg(t('ui.storageWidget.segments.system'), d.db_bytes, 'bg-gray-400'),
    )
  }
  return segs
})

const filteredSeg = computed(() => activeFilter.value ? segments.value.find(s => s.label === activeFilter.value) : null)

/** The size in the header: the picked row, else uploads under a cap, else the used total. */
const headlineSize = computed(() => {
  if (filteredSeg.value) return sizeLabel(filteredSeg.value.bytes)
  if (uploadCap.value !== null) return formatSizeDown(props.stats.disk.upload_bytes)
  return formatSize(usedBytes.value)
})
</script>

<template>
  <div
    class="bg-admin-surface rounded-lg border p-4"
    :class="warning === 'critical' ? 'border-red-300' : warning === 'warning' ? 'border-amber-300' : 'border-admin-border'"
  >
    <!-- LG: stats row -->
    <div v-if="size === 'lg'" class="flex flex-wrap items-center gap-4 sm:gap-6 mb-3">
      <div class="text-center">
        <div class="text-lg font-bold">{{ stats.media_file_count }}</div>
        <div class="text-[11px] text-admin-muted">{{ t('ui.storageWidget.files') }}</div>
      </div>
      <div class="w-px h-8 bg-admin-border hidden sm:block"></div>
      <div class="text-center">
        <div class="text-lg font-bold">{{ formatSize(usedBytes) }}</div>
        <div class="text-[11px] text-admin-muted">{{ sizeMode === 'current' ? t('ui.storageWidget.active') : t('ui.storageWidget.total') }}</div>
      </div>
      <div class="w-px h-8 bg-admin-border hidden sm:block"></div>
      <div class="text-center">
        <div class="text-lg font-bold" :class="diskFree === null ? 'text-admin-muted' : 'text-admin-success-text'">{{ sizeLabel(diskFree) }}</div>
        <div class="text-[11px] text-admin-muted">{{ t('ui.storageWidget.free') }}</div>
      </div>
      <div class="flex-1"></div>
    </div>

    <!-- SM/MD: header -->
    <div v-if="size !== 'lg'" class="flex items-baseline justify-between mb-1">
      <div>
        <div class="text-[11px] uppercase tracking-wider text-admin-muted mb-1">
          {{ uploadCap !== null && !filteredSeg ? t('ui.storageWidget.uploads') : t('ui.storageWidget.storage') }}
          <template v-if="activeFilter">
            — <span class="text-admin-accent font-semibold normal-case">{{ activeFilter }}</span>
            <button class="text-[11px] text-admin-accent bg-transparent border-none cursor-pointer ml-1 hover:underline" @click="activeFilter = null">{{ t('ui.storageWidget.clear') }}</button>
          </template>
        </div>
        <div
          class="font-bold"
          :class="[size === 'sm' ? 'text-base' : 'text-xl', warning === 'critical' ? 'text-admin-danger-text' : warning === 'warning' ? 'text-admin-warning-text' : '']"
        >
          {{ headlineSize }}
          <span class="text-sm font-normal text-admin-muted" v-if="filteredSeg">
            {{ t('ui.storageWidget.ofTotal', { size: formatSize(usedBytes) }) }}
          </span>
          <span class="text-sm font-normal text-admin-muted" v-else-if="uploadCap !== null">
            {{ t('ui.storageWidget.ofCap', { size: formatUploadSize(uploadCap) }) }}
          </span>
          <span class="text-sm font-normal text-admin-muted" v-else-if="capacity !== null">
            / {{ formatSize(capacity) }}
          </span>
        </div>
      </div>
      <div class="text-xs text-admin-muted">
        <template v-if="filteredSeg"><template v-if="filteredSeg.bytes !== null">{{ Math.round(filteredSeg.pct) }}%</template></template>
        <template v-else-if="uploadCap !== null">{{ t('ui.storageWidget.pctUsed', { pct: Math.round(uploadPct) }) }}</template>
        <template v-else-if="diskFree === null">{{ t('ui.storageWidget.freeNotMeasured') }}</template>
        <template v-else>{{ t('ui.storageWidget.diskFree', { size: formatSize(diskFree) }) }}</template>
      </div>
    </div>

    <!-- Toggles (md, lg) -->
    <div v-if="size !== 'sm'" class="flex flex-col sm:flex-row gap-1.5 sm:gap-2 my-2">
      <!-- LG: filter label if active -->
      <template v-if="size === 'lg' && activeFilter">
        <div class="text-xs text-admin-muted flex items-center gap-1 mr-2">
          {{ t('ui.storageWidget.showing') }}: <span class="font-semibold text-admin-accent">{{ activeFilter }}</span>
          <button class="text-[11px] text-admin-accent bg-transparent border-none cursor-pointer hover:underline" @click="activeFilter = null">{{ t('ui.storageWidget.clear') }}</button>
        </div>
      </template>
      <div class="inline-flex border border-admin-border rounded-md overflow-hidden text-[11px]">
        <button
          class="px-2 py-1 border-none cursor-pointer font-medium transition-colors focus-visible:-outline-offset-2"
          :class="sizeMode === 'total' ? 'bg-admin-accent-soft text-admin-accent-text' : 'bg-admin-surface text-admin-muted hover:bg-admin-accent-soft'"
          @click="setSizeMode('total')"
        >{{ t('ui.storageWidget.total') }}</button>
        <button
          class="px-2 py-1 border-none border-l border-l-admin-border cursor-pointer font-medium transition-colors focus-visible:-outline-offset-2"
          :class="sizeMode === 'current' ? 'bg-admin-accent-soft text-admin-accent-text' : 'bg-admin-surface text-admin-muted hover:bg-admin-accent-soft'"
          @click="setSizeMode('current')"
        >{{ t('ui.storageWidget.current') }}</button>
      </div>
      <div class="inline-flex border border-admin-border rounded-md overflow-hidden text-[11px]">
        <button
          class="px-2 py-1 border-none cursor-pointer font-medium transition-colors focus-visible:-outline-offset-2"
          :class="groupMode === 'location' ? 'bg-admin-accent-soft text-admin-accent-text' : 'bg-admin-surface text-admin-muted hover:bg-admin-accent-soft'"
          @click="setGroupMode('location')"
        >{{ t('ui.storageWidget.byLocation') }}</button>
        <button
          class="px-2 py-1 border-none border-l border-l-admin-border cursor-pointer font-medium transition-colors focus-visible:-outline-offset-2"
          :class="groupMode === 'type' ? 'bg-admin-accent-soft text-admin-accent-text' : 'bg-admin-surface text-admin-muted hover:bg-admin-accent-soft'"
          @click="setGroupMode('type')"
        >{{ t('ui.storageWidget.byType') }}</button>
      </div>
    </div>

    <!-- Uploads against the site cap -->
    <div
      v-if="uploadCap !== null"
      role="progressbar"
      :aria-label="t('ui.storageWidget.uploads')"
      :aria-valuenow="Math.round(uploadBarPct)"
      aria-valuemin="0"
      aria-valuemax="100"
      class="bg-admin-accent-soft rounded-full overflow-hidden flex"
      :class="size === 'sm' ? 'h-1.5 my-2' : 'h-2 my-3'"
    >
      <div class="h-full bg-admin-accent" :style="{ width: `${uploadBarPct}%` }"></div>
    </div>

    <!-- Segmented bar -->
    <div v-else class="bg-admin-accent-soft rounded-full overflow-hidden flex" :class="size === 'sm' ? 'h-1.5 my-2' : 'h-2 my-3'">
      <div
        v-for="seg in segments"
        :key="seg.label"
        :class="[seg.color, activeFilter && activeFilter !== seg.label ? 'opacity-20' : '']"
        :style="{ width: barWidth(seg) }"
        class="h-full transition-opacity cursor-pointer"
        @click="toggleFilter(seg.label)"
      ></div>
    </div>

    <!-- SM: legend only -->
    <div v-if="size === 'sm'" class="flex flex-wrap gap-x-3 gap-y-0.5">
      <div
        v-for="seg in segments"
        :key="seg.label"
        class="flex items-center gap-1 text-[11px] cursor-pointer transition-opacity"
        :class="activeFilter && activeFilter !== seg.label ? 'opacity-30' : 'text-admin-muted'"
        @click="toggleFilter(seg.label)"
      >
        <div class="w-1.5 h-1.5 rounded-sm" :class="seg.color"></div>
        {{ seg.label }} {{ sizeLabel(seg.bytes) }}
      </div>
    </div>

    <!-- MD: single-col rows -->
    <div v-if="size === 'md'">
      <div
        v-for="seg in segments"
        :key="seg.label"
        class="flex items-center gap-2 py-1 border-b border-admin-border last:border-0 cursor-pointer rounded transition-opacity"
        :class="[
          activeFilter === seg.label ? 'bg-admin-accent-soft' : '',
          activeFilter && activeFilter !== seg.label ? 'opacity-30' : '',
        ]"
        @click="toggleFilter(seg.label)"
      >
        <div class="flex items-center gap-1.5 min-w-24 text-xs text-admin-muted" :class="activeFilter === seg.label ? 'font-semibold' : ''">
          <div class="w-2 h-2 rounded-sm shrink-0" :class="seg.color"></div>
          {{ seg.label }}
        </div>
        <div class="flex-1 h-1 bg-admin-accent-soft rounded-full overflow-hidden">
          <div class="h-full rounded-full" :class="seg.color" :style="{ width: barWidth(seg) }"></div>
        </div>
        <div class="text-xs tabular-nums min-w-16 text-right" :class="activeFilter === seg.label ? 'text-admin-fg font-semibold' : 'text-admin-muted'">
          {{ sizeLabel(seg.bytes) }}
        </div>
      </div>
      <div class="flex items-center gap-2 pt-2 mt-1 border-t border-admin-border">
        <div class="min-w-24 text-xs font-semibold text-admin-fg">{{ sizeMode === 'current' ? t('ui.storageWidget.active') : t('ui.storageWidget.total') }}</div>
        <div class="flex-1"></div>
        <div class="text-xs font-semibold text-admin-fg tabular-nums min-w-16 text-right">{{ formatSize(usedBytes) }}</div>
      </div>
    </div>

    <!-- LG: 2-col rows -->
    <div v-if="size === 'lg'" class="grid grid-cols-1 sm:grid-cols-2 gap-x-6">
      <div
        v-for="seg in segments"
        :key="seg.label"
        class="flex items-center gap-2 py-1 border-b border-admin-border cursor-pointer rounded transition-opacity"
        :class="[
          activeFilter === seg.label ? 'bg-admin-accent-soft' : '',
          activeFilter && activeFilter !== seg.label ? 'opacity-30' : '',
        ]"
        @click="toggleFilter(seg.label)"
      >
        <div class="flex items-center gap-1.5 min-w-20 text-xs text-admin-muted" :class="activeFilter === seg.label ? 'font-semibold' : ''">
          <div class="w-2 h-2 rounded-sm shrink-0" :class="seg.color"></div>
          {{ seg.label }}
        </div>
        <div class="flex-1 h-1 bg-admin-accent-soft rounded-full overflow-hidden">
          <div class="h-full rounded-full" :class="seg.color" :style="{ width: barWidth(seg) }"></div>
        </div>
        <div class="text-xs tabular-nums min-w-14 text-right" :class="activeFilter === seg.label ? 'text-admin-fg font-semibold' : 'text-admin-muted'">
          {{ sizeLabel(seg.bytes) }}
        </div>
      </div>
    </div>

    <!-- Warnings -->
    <div v-if="warning === 'warning'" class="mt-3 text-xs text-admin-warning-text flex items-center gap-1">
      <div class="i-carbon-warning text-sm"></div>
      {{ t('ui.storageWidget.warningMessage') }}
    </div>
    <div v-if="warning === 'critical'" class="mt-3 text-xs text-admin-danger-text flex items-center gap-1">
      <div class="i-carbon-warning-filled text-sm"></div>
      {{ t('ui.storageWidget.criticalMessage') }}
    </div>
  </div>
</template>
