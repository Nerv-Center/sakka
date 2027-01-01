<script setup lang="ts">
/**
 * Scope-aware media grid. House (scope = null) → the global readable-scoped
 * listMedia(); a space (scope = that space) → the per-space readable-scoped
 * GET /spaces/{space}/media. Both shapes normalize to one grid item.
 * In a space a card selects the file and shows its details beside the grid;
 * in the house view a card opens the file.
 */
import { ref, computed, watch, onMounted } from 'vue'
import { useI18n } from 'vue-i18n'
import { listMedia, listSpaceMedia, setMediaVisibility } from '@/api/media'
import type { SpaceInfo } from '@/api/types'
import MediaFileDetails, { type MediaFileDetailsFile } from '@/components/media/MediaFileDetails.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import { toErrorMessage } from '@/utils/error'

const props = defineProps<{ scope: SpaceInfo | null }>()
const { t } = useI18n()

interface Item { key: string; name: string; url: string; size: number; contentType: string; isImage: boolean; isPrivate: boolean }

const items = ref<Item[]>([])
const loading = ref(true)
const error = ref('')
/** The last failed visibility change; a failed load in `error` stays apart from it. */
const visibilityError = ref('')

const IMG_EXT = /\.(png|jpe?g|gif|webp|svg|avif|bmp|ico)$/i
function basename(p: string) { const i = p.lastIndexOf('/'); return i >= 0 ? p.slice(i + 1) : p }

async function load() {
  loading.value = true
  error.value = ''
  try {
    if (props.scope) {
      const m = await listSpaceMedia(props.scope.slug)
      items.value = m.map(e => ({
        key: e.filename, name: basename(e.filename), url: e.url, size: e.size, contentType: e.content_type,
        isImage: e.content_type.startsWith('image/') || IMG_EXT.test(e.filename), isPrivate: e.is_private,
      }))
    } else {
      const m = await listMedia()
      items.value = m.map(e => ({
        key: e.name, name: basename(e.name), url: e.url, size: e.size, contentType: '',
        isImage: IMG_EXT.test(e.name), isPrivate: false,
      }))
    }
  } catch (e) {
    error.value = toErrorMessage(e, t('kanri.panels.mediaPanel.loadError'))
  } finally {
    loading.value = false
  }
}
onMounted(load)

const search = ref('')
const filtered = computed(() => {
  const q = search.value.trim().toLowerCase()
  return q ? items.value.filter(i => i.name.toLowerCase().includes(q)) : items.value
})

const selectedKey = ref<string | null>(null)
const selected = computed(() => items.value.find(i => i.key === selectedKey.value) ?? null)
const selectedFile = computed<MediaFileDetailsFile | null>(() => selected.value && {
  filename: selected.value.key,
  url: selected.value.url,
  size: selected.value.size,
  content_type: selected.value.contentType,
  is_private: selected.value.isPrivate,
})

// The edit right comes from the selected file's metadata response; until it
// arrives the fields stay read-only.
const canEdit = ref(false)
watch(selectedKey, () => { canEdit.value = false })

function handleCardClick(it: Item) {
  selectedKey.value = selectedKey.value === it.key ? null : it.key
}

function openSelectedPreview() {
  if (selected.value) window.open(selected.value.url, '_blank', 'noopener')
}

async function toggleSelectedVisibility() {
  const item = selected.value
  if (!item || !canEdit.value) return
  visibilityError.value = ''
  try {
    const res = await setMediaVisibility(item.key, !item.isPrivate)
    item.isPrivate = res.is_private
  } catch (e) {
    visibilityError.value = toErrorMessage(e, t('kanri.panels.mediaPanel.visibilityError'))
  }
}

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
      <input v-model="search" data-search class="media-search" type="text" :placeholder="t('kanri.panels.mediaPanel.searchPlaceholder')" data-testid="kanri-media-search" />
      <div class="media-count">{{ filtered.length }} {{ filtered.length === 1 ? t('kanri.panels.mediaPanel.file') : t('kanri.panels.mediaPanel.files') }}</div>
    </div>

    <ErrorBanner v-if="error" :message="error" :dismissible="false" />
    <ErrorBanner v-if="visibilityError" :message="visibilityError" @dismiss="visibilityError = ''" />
    <LoadingPlaceholder v-if="loading" :text="t('kanri.panels.mediaPanel.loading')" />
    <EmptyState v-else-if="!filtered.length && !error" compact>
      <template v-if="!items.length">{{ scope ? t('kanri.panels.mediaPanel.noMediaInSpace') : t('kanri.panels.mediaPanel.noMedia') }}</template>
      <template v-else>{{ t('kanri.panels.mediaPanel.noMatchingMedia') }}</template>
    </EmptyState>

    <div v-else class="body">
      <div class="grid" data-testid="kanri-media-grid">
        <component
          :is="scope ? 'button' : 'a'"
          v-for="it in filtered" :key="it.key"
          class="card" :class="{ selected: scope && it.key === selectedKey }" :title="it.name"
          v-bind="scope
            ? { type: 'button', 'aria-pressed': it.key === selectedKey, 'data-testid': 'kanri-media-card', onClick: () => handleCardClick(it) }
            : { href: it.url, target: '_blank', rel: 'noopener', 'data-testid': 'kanri-media-card' }"
        >
          <div class="thumb">
            <img v-if="it.isImage" :src="it.url" :alt="it.name" loading="lazy" />
            <span v-else class="ext">{{ ext(it.name) }}</span>
          </div>
          <div class="meta">
            <span class="name">{{ it.name }}</span>
            <span class="sub">{{ fmtSize(it.size) }}<span v-if="it.isPrivate" class="priv">, {{ t('kanri.panels.mediaPanel.private') }}</span></span>
          </div>
        </component>
      </div>
      <div v-if="scope && selectedFile" class="details" data-testid="kanri-media-details">
        <MediaFileDetails
          :file="selectedFile"
          :can-edit="canEdit"
          @loaded="metadata => canEdit = metadata.can_edit"
          @open-preview="openSelectedPreview"
          @toggle-visibility="toggleSelectedVisibility"
        />
      </div>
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
.body { display: flex; align-items: flex-start; gap: 24px; }
.details { flex: 0 0 260px; position: sticky; top: 0; }
@media (max-width: 600px) {
  .body { flex-direction: column; align-items: stretch; }
  .details { flex: 0 0 auto; position: static; width: 100%; }
}
.grid { flex: 1 1 auto; min-width: 0; display: grid; grid-template-columns: repeat(auto-fill, minmax(160px, 1fr)); gap: 14px; }
.card {
  display: flex; flex-direction: column; text-decoration: none; color: inherit;
  background: var(--admin-surface); border: 1px solid var(--admin-border);
  border-radius: 10px; overflow: hidden; transition: border-color .12s;
  padding: 0; font: inherit; text-align: left; cursor: pointer;
}
.card:hover { border-color: var(--admin-accent); }
.card.selected { border-color: var(--admin-accent); box-shadow: 0 0 0 1px var(--admin-accent); }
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
