<script setup lang="ts">
/**
 * Scope-aware media grid. House (scope = null) → the global readable-scoped
 * listMedia(); a space (scope = that space) → the per-space readable-scoped
 * GET /spaces/{space}/media. Both shapes normalize to one grid item.
 */
import { ref, computed, onMounted, watch } from 'vue'
import { listMedia, listSpaceMedia } from '@/api/client'
import type { SpaceInfo } from '@/api/types'
import EmptyState from '@/components/ui/EmptyState.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import { toErrorMessage } from '@/utils/error'

const props = defineProps<{ scope: SpaceInfo | null }>()

interface Item { key: string; name: string; url: string; size: number; isImage: boolean; isPrivate: boolean }

const items = ref<Item[]>([])
const loading = ref(true)
const error = ref('')

const IMG_EXT = /\.(png|jpe?g|gif|webp|svg|avif|bmp|ico)$/i
function basename(p: string) { const i = p.lastIndexOf('/'); return i >= 0 ? p.slice(i + 1) : p }

async function load() {
  loading.value = true
  error.value = ''
  try {
    if (props.scope) {
      const m = await listSpaceMedia(props.scope.slug)
      items.value = m.map(e => ({
        key: e.filename, name: basename(e.filename), url: e.url, size: e.size,
        isImage: e.content_type.startsWith('image/') || IMG_EXT.test(e.filename), isPrivate: e.is_private,
      }))
    } else {
      const m = await listMedia()
      items.value = m.map(e => ({
        key: e.name, name: basename(e.name), url: e.url, size: e.size,
        isImage: IMG_EXT.test(e.name), isPrivate: false,
      }))
    }
  } catch (e) {
    error.value = toErrorMessage(e, 'Failed to load media')
  } finally {
    loading.value = false
  }
}
onMounted(load)
// Reload when the active space changes: SpaceView reuses this instance across
// /s/<a>/media -> /s/<b>/media, so onMounted alone would keep showing space A's
// media. Mirrors OverviewPanel / PostsPanel / WritePanel.
watch(() => props.scope?.slug, load)

const search = ref('')
const filtered = computed(() => {
  const q = search.value.trim().toLowerCase()
  return q ? items.value.filter(i => i.name.toLowerCase().includes(q)) : items.value
})

function fmtSize(n: number) {
  if (n < 1024) return `${n} B`
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(0)} KB`
  return `${(n / 1024 / 1024).toFixed(1)} MB`
}
function ext(name: string) { const i = name.lastIndexOf('.'); return i >= 0 ? name.slice(i + 1).toUpperCase() : 'FILE' }
</script>

<template>
  <div class="media">
    <div class="media-bar">
      <input v-model="search" class="media-search" type="text" placeholder="Search media…" data-testid="kanri-media-search" />
      <div class="media-count">{{ filtered.length }} {{ filtered.length === 1 ? 'file' : 'files' }}</div>
    </div>

    <ErrorBanner v-if="error" :message="error" :dismissible="false" />
    <LoadingPlaceholder v-if="loading" text="Loading media…" />
    <EmptyState v-else-if="!filtered.length && !error">
      <template v-if="!items.length">No media{{ scope ? ' in this space' : '' }} yet.</template>
      <template v-else>No matching media.</template>
    </EmptyState>

    <div v-else class="grid" data-testid="kanri-media-grid">
      <a
        v-for="it in filtered" :key="it.key"
        class="card" :href="it.url" target="_blank" rel="noopener" :title="it.name"
      >
        <div class="thumb">
          <img v-if="it.isImage" :src="it.url" :alt="it.name" loading="lazy" />
          <span v-else class="ext">{{ ext(it.name) }}</span>
        </div>
        <div class="meta">
          <span class="name">{{ it.name }}</span>
          <span class="sub">{{ fmtSize(it.size) }}<span v-if="it.isPrivate" class="priv"> · private</span></span>
        </div>
      </a>
    </div>
  </div>
</template>

<style scoped>
.media { padding: 22px 28px; }
.media-bar { display: flex; align-items: center; gap: 12px; margin-bottom: 16px; }
.media-search {
  flex: 0 1 320px; font-size: 13px; padding: 7px 12px;
  background: var(--admin-surface); color: var(--admin-fg);
  border: 1px solid var(--admin-border); border-radius: 8px; outline: none;
}
.media-search:focus { border-color: var(--admin-accent); }
.media-count { font-size: 12px; color: var(--admin-muted); }
.grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(160px, 1fr)); gap: 14px; }
.card {
  display: flex; flex-direction: column; text-decoration: none; color: inherit;
  background: var(--admin-surface); border: 1px solid var(--admin-border);
  border-radius: 10px; overflow: hidden; transition: border-color .12s;
}
.card:hover { border-color: var(--admin-accent); }
.thumb {
  aspect-ratio: 4 / 3; background: var(--admin-accent-soft);
  display: flex; align-items: center; justify-content: center; overflow: hidden;
}
.thumb img { width: 100%; height: 100%; object-fit: cover; }
.ext {
  font-family: 'JetBrains Mono', ui-monospace, monospace; font-size: 13px; font-weight: 600;
  letter-spacing: .08em; color: var(--admin-accent);
}
.meta { padding: 8px 10px; display: flex; flex-direction: column; gap: 2px; min-width: 0; }
.name { font-size: 12.5px; color: var(--admin-fg); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.sub { font-size: 11px; color: var(--admin-muted); }
.priv { color: var(--admin-accent); }
</style>
