<script setup lang="ts">
// theme-palette-file: storage-breakdown chart segments are a categorical
// colour palette (Media / Posts / Images), not UI accents.
import { ref, computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { StatsResponse } from '@/api/types'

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

const capacity = computed(() => {
  const d = props.stats.disk
  if (d.quota > 0) return d.quota
  return d.total_bytes + d.disk_free
})

const usedBytes = computed(() => {
  const d = props.stats.disk
  return sizeMode.value === 'current' ? d.media_bytes + d.content_bytes : d.total_bytes
})

const usedPct = computed(() => {
  if (capacity.value === 0) return 0
  return Math.min(100, usedBytes.value / capacity.value * 100)
})

const warning = computed(() => {
  const pct = usedPct.value
  if (pct >= 95) return 'critical'
  if (pct >= 80) return 'warning'
  return 'ok'
})

interface Segment { label: string; bytes: number | null; pct: number; color: string }

const segments = computed<Segment[]>(() => {
  const d = props.stats.disk
  const x = props.stats.media_types
  const total = usedBytes.value || 1
  const dbBytes = d.db_bytes ?? null
  const dbPct = (dbBytes ?? 0) / total * 100

  if (groupMode.value === 'location') {
    if (sizeMode.value === 'current') {
      return [
        { label: t('ui.storageWidget.segments.media'), bytes: d.media_bytes, pct: d.media_bytes / total * 100, color: 'bg-indigo-500' },
        { label: t('ui.storageWidget.segments.content'), bytes: d.content_bytes, pct: d.content_bytes / total * 100, color: 'bg-emerald-500' },
      ]
    }
    return [
      { label: t('ui.storageWidget.segments.media'), bytes: d.media_bytes, pct: d.media_bytes / total * 100, color: 'bg-indigo-500' },
      { label: t('ui.storageWidget.segments.content'), bytes: d.content_bytes, pct: d.content_bytes / total * 100, color: 'bg-emerald-500' },
      { label: t('ui.storageWidget.segments.build'), bytes: d.output_bytes, pct: d.output_bytes / total * 100, color: 'bg-amber-500' },
      { label: t('ui.storageWidget.segments.database'), bytes: dbBytes, pct: dbPct, color: 'bg-gray-400' },
    ]
  }

  const segs: Segment[] = [
    { label: t('ui.storageWidget.segments.images'), bytes: x.images, pct: x.images / total * 100, color: 'bg-indigo-400' },
    { label: t('ui.storageWidget.segments.video'), bytes: x.video, pct: x.video / total * 100, color: 'bg-pink-400' },
    { label: t('ui.storageWidget.segments.audio'), bytes: x.audio, pct: x.audio / total * 100, color: 'bg-emerald-400' },
    { label: t('ui.storageWidget.segments.other'), bytes: x.other, pct: x.other / total * 100, color: 'bg-gray-300' },
  ]
  if (sizeMode.value === 'total') {
    segs.push(
      { label: t('ui.storageWidget.segments.posts'), bytes: d.content_bytes, pct: d.content_bytes / total * 100, color: 'bg-blue-400' },
      { label: t('ui.storageWidget.segments.build'), bytes: d.output_bytes, pct: d.output_bytes / total * 100, color: 'bg-amber-400' },
      { label: t('ui.storageWidget.segments.system'), bytes: dbBytes, pct: dbPct, color: 'bg-gray-400' },
    )
  } else {
    segs.push(
      { label: t('ui.storageWidget.segments.posts'), bytes: d.content_bytes, pct: d.content_bytes / total * 100, color: 'bg-blue-400' },
    )
  }
  return segs
})

const filteredSeg = computed(() => activeFilter.value ? segments.value.find(s => s.label === activeFilter.value) : null)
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
      <div v-if="stats.disk.disk_free > 0" class="text-center">
        <div class="text-lg font-bold text-emerald-600">{{ formatSize(stats.disk.disk_free) }}</div>
        <div class="text-[11px] text-admin-muted">{{ t('ui.storageWidget.free') }}</div>
      </div>
      <div class="flex-1"></div>
    </div>

    <!-- SM/MD: header -->
    <div v-if="size !== 'lg'" class="flex items-baseline justify-between mb-1">
      <div>
        <div class="text-[11px] uppercase tracking-wider text-admin-muted mb-1">
          {{ t('ui.storageWidget.storage') }}{{ activeFilter ? '' : '' }}
          <template v-if="activeFilter">
            — <span class="text-admin-accent font-semibold normal-case">{{ activeFilter }}</span>
            <button class="text-[11px] text-admin-accent bg-transparent border-none cursor-pointer ml-1 hover:underline" @click="activeFilter = null">{{ t('ui.storageWidget.clear') }}</button>
          </template>
        </div>
        <div
          class="font-bold"
          :class="[size === 'sm' ? 'text-base' : 'text-xl', warning === 'critical' ? 'text-red-600' : warning === 'warning' ? 'text-amber-600' : '']"
        >
          {{ filteredSeg ? sizeLabel(filteredSeg.bytes) : formatSize(usedBytes) }}
          <span class="text-sm font-normal text-admin-muted" v-if="!filteredSeg">
            / {{ formatSize(capacity) }}
          </span>
          <span class="text-sm font-normal text-admin-muted" v-else>
            {{ t('ui.storageWidget.ofTotal', { size: formatSize(usedBytes) }) }}
          </span>
        </div>
      </div>
      <div class="text-xs text-admin-muted">
        <template v-if="filteredSeg"><template v-if="filteredSeg.bytes !== null">{{ Math.round(filteredSeg.pct) }}%</template></template>
        <template v-else-if="stats.disk.disk_free > 0 && stats.disk.quota === 0">{{ t('ui.storageWidget.diskFree', { size: formatSize(stats.disk.disk_free) }) }}</template>
        <template v-else-if="stats.disk.quota > 0">{{ t('ui.storageWidget.pctUsed', { pct: Math.round(usedPct) }) }}</template>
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
          class="px-2 py-1 border-none cursor-pointer font-medium transition-colors"
          :class="sizeMode === 'total' ? 'bg-admin-accent-soft text-admin-accent' : 'bg-admin-surface text-admin-muted hover:bg-admin-accent-soft'"
          @click="setSizeMode('total')"
        >{{ t('ui.storageWidget.total') }}</button>
        <button
          class="px-2 py-1 border-none border-l border-l-admin-border cursor-pointer font-medium transition-colors"
          :class="sizeMode === 'current' ? 'bg-admin-accent-soft text-admin-accent' : 'bg-admin-surface text-admin-muted hover:bg-admin-accent-soft'"
          @click="setSizeMode('current')"
        >{{ t('ui.storageWidget.current') }}</button>
      </div>
      <div class="inline-flex border border-admin-border rounded-md overflow-hidden text-[11px]">
        <button
          class="px-2 py-1 border-none cursor-pointer font-medium transition-colors"
          :class="groupMode === 'location' ? 'bg-admin-accent-soft text-admin-accent' : 'bg-admin-surface text-admin-muted hover:bg-admin-accent-soft'"
          @click="setGroupMode('location')"
        >{{ t('ui.storageWidget.byLocation') }}</button>
        <button
          class="px-2 py-1 border-none border-l border-l-admin-border cursor-pointer font-medium transition-colors"
          :class="groupMode === 'type' ? 'bg-admin-accent-soft text-admin-accent' : 'bg-admin-surface text-admin-muted hover:bg-admin-accent-soft'"
          @click="setGroupMode('type')"
        >{{ t('ui.storageWidget.byType') }}</button>
      </div>
    </div>

    <!-- Segmented bar -->
    <div class="bg-admin-accent-soft rounded-full overflow-hidden flex" :class="size === 'sm' ? 'h-1.5 my-2' : 'h-2 my-3'">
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
    <div v-if="warning === 'warning'" class="mt-3 text-xs text-amber-600 flex items-center gap-1">
      <div class="i-carbon-warning text-sm"></div>
      {{ t('ui.storageWidget.warningMessage') }}
    </div>
    <div v-if="warning === 'critical'" class="mt-3 text-xs text-red-600 flex items-center gap-1">
      <div class="i-carbon-warning-filled text-sm"></div>
      {{ t('ui.storageWidget.criticalMessage') }}
    </div>
  </div>
</template>
