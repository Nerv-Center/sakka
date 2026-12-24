<script setup lang="ts">
import { ref, computed, onBeforeUnmount } from 'vue'
import { useI18n } from 'vue-i18n'
import type { MediaEntry } from '@/api/types'
import { uploadMedia } from '@/api/media'
import { PartialUploadError } from '@/api/media-upload'
import { isImageFile } from '@/utils/mediaTypes'
import { mediaAddress } from '@/utils/mediaPath'
import { rememberMediaUrls } from '@/composables/useMediaUrls'
import { toErrorMessage } from '@/utils/error'
import { libraryDetails, type LibraryDetails } from '@/composables/useLibraryAlt'
import UploadUsageLine from '@/components/media/UploadUsageLine.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import EmptyState from '@/components/ui/EmptyState.vue'

const props = defineProps<{
  /** All available media items */
  mediaItems: MediaEntry[]
  loading: boolean
  /** Post body for detecting which media is referenced */
  body?: string
  /** Multi-select mode: user picks multiple images (for carousel/compare) */
  multiSelect?: boolean
  /** Minimum number of selections required in multi-select mode */
  minSelect?: number
  /** Label shown at the top */
  title?: string
  /** Current space slug — filters to show space media first */
  space?: string
  /** Space an upload is stored in when `space` is not set. With neither, the file is shared. */
  uploadSpace?: string
  /** Snippet type — enables extra options (e.g. fit selector for carousel) */
  snippetType?: 'carousel' | 'compare'
}>()

const emit = defineEmits<{
  /** Single image selected (single-select mode): the address to store, `/media/<name>` on every storage, with the library's alt text and caption at that moment, or `null` when they could not be read */
  select: [url: string, details: LibraryDetails | null]
  /** Multiple images selected (multi-select mode), as addresses to store */
  'multi-select': [urls: string[], options?: { fit?: string }]
  /** Find this media in the editor */
  find: [media: MediaEntry]
  /** Media list changed (after upload) */
  'media-changed': []
}>()

const { t } = useI18n()

const search = ref('')
const selectedNames = ref<string[]>([])
const mediaTab = ref<'space' | 'all'>(props.space ? 'space' : 'all')
const carouselFit = ref('cover')
const usageLine = ref<InstanceType<typeof UploadUsageLine>>()
const usageShown = ref(false)
const uploadError = ref('')

// Sections collapsed state
const inPostCollapsed = ref(false)
const availableCollapsed = ref(false)

// Detect which media is referenced in the post body
const postMediaRefs = computed(() => {
  if (!props.body) return new Set<string>()
  const patterns = [/media\("([^"]+)"\)/g, /web-img\("([^"]+)"\)/g, /image\("([^"]+)"\)/g]
  const refs = new Set<string>()
  for (const pattern of patterns) {
    for (const match of props.body.matchAll(pattern)) refs.add(match[1]!)
  }
  return refs
})

const allFiltered = computed(() => {
  const q = search.value.toLowerCase()
  return props.mediaItems.filter(m => {
    if (q && !m.name.toLowerCase().includes(q)) return false
    return true
  })
})

// Filter by active tab
const visibleMedia = computed(() => {
  if (mediaTab.value === 'all' || !props.space) return allFiltered.value
  return allFiltered.value.filter(m =>
    m.name.startsWith(props.space + '/') || !m.name.includes('/')
  )
})

const isInPost = (file: MediaEntry) => [file.name, mediaAddress(file.name), file.url].some(source => postMediaRefs.value.has(source))
const mediaInPost = computed(() => visibleMedia.value.filter(isInPost))
const mediaAvailable = computed(() => visibleMedia.value.filter(file => !isInPost(file)))

function handleClick(file: MediaEntry) {
  if (props.multiSelect) {
    const idx = selectedNames.value.indexOf(file.name)
    if (idx !== -1) {
      selectedNames.value.splice(idx, 1)
    } else {
      selectedNames.value.push(file.name)
    }
  } else {
    void select(file)
  }
}

const reading = ref(false)
const controller = new AbortController()
onBeforeUnmount(() => { controller.abort() })

/** Emits `select` once the file's alt text and caption are read; a failed read sends `null`. A click while a read runs is ignored, and a closed browser emits nothing. */
async function select(file: { name: string; url: string }) {
  if (reading.value) return
  reading.value = true
  let details: LibraryDetails | null
  try { details = await libraryDetails(file.name) } finally { reading.value = false }
  if (controller.signal.aborted) return
  rememberMediaUrls([file])
  emit('select', mediaAddress(file.name), details)
}

function confirmMultiSelect() {
  const options = props.snippetType === 'carousel' ? { fit: carouselFit.value } : undefined
  emit('multi-select', selectedNames.value.map(mediaAddress), options)
}

/** Get the 1-based selection order number, or 0 if not selected */
function selectionOrder(name: string): number {
  return selectedNames.value.indexOf(name) + 1
}

function handleFind(file: MediaEntry) {
  emit('find', file)
}

function selectUploaded(entries: MediaEntry[]) {
  if (entries.length > 0 && !props.multiSelect) void select(entries[0]!)
}

async function handleUpload(event: Event) {
  const input = event.target as HTMLInputElement
  if (!input.files?.length) return
  uploadError.value = ''
  try {
    selectUploaded(await uploadMedia(input.files, props.space || props.uploadSpace || undefined))
  } catch (e: unknown) {
    uploadError.value = toErrorMessage(e, t('editor.mediaBrowser.uploadFailed'))
    if (e instanceof PartialUploadError) selectUploaded(e.entries)
  } finally {
    // Files stored before a refused one in the same selection are in the list too.
    emit('media-changed')
    void usageLine.value?.reload()
  }
  input.value = ''
}

function isSelected(name: string) {
  return selectedNames.value.includes(name)
}
</script>

<template>
  <div class="flex flex-col overflow-hidden h-full">
    <!-- Header -->
    <div class="px-3 py-1.5 border-b border-admin-border text-xs text-admin-muted flex items-center gap-2 shrink-0">
      {{ title || (multiSelect ? t('editor.mediaBrowser.selectImages') : t('editor.mediaBrowser.media')) }}
      <span v-if="loading" class="text-admin-warning-text">{{ t('editor.mediaBrowser.loading') }}</span>
      <span v-if="multiSelect && selectedNames.length > 0" class="text-admin-accent font-medium">
        {{ t('editor.mediaBrowser.selected', { n: selectedNames.length }) }}
      </span>
    </div>

    <!-- Upload usage and the last upload's refusal -->
    <div v-show="usageShown || uploadError" class="upload-usage-row px-3 py-2.5 border-b border-admin-border shrink-0">
      <UploadUsageLine ref="usageLine" flush @shown="usageShown = $event" />
      <ErrorBanner v-if="uploadError" class="upload-banner" :class="{ 'upload-banner--below': usageShown }" :message="uploadError" @dismiss="uploadError = ''" />
    </div>

    <!-- Space / All tabs -->
    <div v-if="space" class="flex border-b border-admin-border shrink-0 px-3">
      <button
        class="px-3 py-1.5 text-xs border-b-2 bg-transparent border-none cursor-pointer transition-colors"
        :class="mediaTab === 'space' ? 'border-b-admin-accent text-admin-accent font-medium' : 'border-b-transparent text-admin-muted hover:text-admin-fg'"
        @click="mediaTab = 'space'"
      >{{ space }}</button>
      <button
        class="px-3 py-1.5 text-xs border-b-2 bg-transparent border-none cursor-pointer transition-colors"
        :class="mediaTab === 'all' ? 'border-b-admin-accent text-admin-accent font-medium' : 'border-b-transparent text-admin-muted hover:text-admin-fg'"
        @click="mediaTab = 'all'"
      >{{ t('editor.mediaBrowser.allMedia') }}</button>
    </div>

    <!-- Search -->
    <div class="px-3 py-2 border-b border-admin-border shrink-0">
      <input
        v-model="search"
        type="text"
        :placeholder="t('editor.mediaBrowser.searchPlaceholder')"
        class="w-full px-2 py-1 text-xs rounded border border-admin-border bg-admin-surface text-admin-fg outline-none focus:border-admin-accent"
      >
    </div>

    <!-- Body -->
    <div v-if="loading" class="flex-1 flex items-center justify-center">
      <span class="text-xs text-admin-muted">{{ t('editor.mediaBrowser.loadingMedia') }}</span>
    </div>

    <div v-else class="flex-1 overflow-y-auto">
      <!-- In this post (collapsible) -->
      <div v-if="body && mediaInPost.length > 0" class="border-b border-admin-border">
        <button
          class="w-full flex items-center gap-1.5 px-3 py-2 text-[10px] text-admin-muted uppercase tracking-wide bg-transparent border-none cursor-pointer hover:bg-admin-accent-soft transition-colors"
          @click="inPostCollapsed = !inPostCollapsed"
        >
          <div :class="inPostCollapsed ? 'i-carbon-chevron-right' : 'i-carbon-chevron-down'" class="text-[9px]"></div>
          {{ t('editor.mediaBrowser.inThisPost', { n: mediaInPost.length }) }}
        </button>
        <div v-if="!inPostCollapsed" class="px-3 pb-3">
          <div class="grid gap-2" style="grid-template-columns: repeat(auto-fill, minmax(80px, 1fr))">
            <div
              v-for="file in mediaInPost" :key="file.name"
              class="rounded border overflow-hidden cursor-pointer transition-all"
              :class="isSelected(file.name)
                ? 'border-admin-accent ring-2 ring-admin-accent'
                : 'border-admin-accent bg-admin-accent-soft hover:border-admin-accent'"
              @click="multiSelect ? handleClick(file) : handleFind(file)"
            >
              <div class="aspect-square bg-admin-bg flex items-center justify-center overflow-hidden relative">
                <img v-if="isImageFile(file.name)" :src="file.url" :alt="file.name" class="w-full h-full object-cover" loading="lazy">
                <div v-else class="i-carbon-document text-2xl text-admin-muted"></div>
                <!-- theme-token-allow: translucent selection wash over media; needs an alpha-composable accent token -->
                <div v-if="isSelected(file.name)" class="absolute inset-0 bg-indigo-500/20 flex items-center justify-center">
                  <span class="w-6 h-6 rounded-full bg-admin-accent text-admin-accent-fg text-xs font-bold flex items-center justify-center shadow">
                    {{ selectionOrder(file.name) }}
                  </span>
                </div>
              </div>
              <div class="px-1.5 py-1">
                <div class="text-[9px] text-admin-muted truncate">{{ file.name.split('/').pop() }}</div>
              </div>
            </div>
          </div>
        </div>
      </div>

      <!-- Available (collapsible) -->
      <div v-if="mediaAvailable.length > 0">
        <button
          class="w-full flex items-center gap-1.5 px-3 py-2 text-[10px] text-admin-muted uppercase tracking-wide bg-transparent border-none cursor-pointer hover:bg-admin-accent-soft transition-colors"
          @click="availableCollapsed = !availableCollapsed"
        >
          <div :class="availableCollapsed ? 'i-carbon-chevron-right' : 'i-carbon-chevron-down'" class="text-[9px]"></div>
          {{ t('editor.mediaBrowser.available', { n: mediaAvailable.length }) }}
        </button>
        <div v-if="!availableCollapsed" class="px-3 pb-3">
          <div class="grid gap-2" style="grid-template-columns: repeat(auto-fill, minmax(80px, 1fr))">
            <div
              v-for="file in mediaAvailable" :key="file.name"
              class="rounded border overflow-hidden cursor-pointer transition-all"
              :class="isSelected(file.name)
                ? 'border-admin-accent ring-2 ring-admin-accent'
                : 'border-admin-border hover:border-admin-accent hover:shadow-sm'"
              @click="handleClick(file)"
            >
              <div class="aspect-square bg-admin-bg flex items-center justify-center overflow-hidden relative">
                <img v-if="isImageFile(file.name)" :src="file.url" :alt="file.name" class="w-full h-full object-cover" loading="lazy">
                <div v-else class="i-carbon-document text-2xl text-admin-muted"></div>
                <!-- theme-token-allow: translucent selection wash over media; needs an alpha-composable accent token -->
                <div v-if="isSelected(file.name)" class="absolute inset-0 bg-indigo-500/20 flex items-center justify-center">
                  <span class="w-6 h-6 rounded-full bg-admin-accent text-admin-accent-fg text-xs font-bold flex items-center justify-center shadow">
                    {{ selectionOrder(file.name) }}
                  </span>
                </div>
              </div>
              <div class="px-1.5 py-1">
                <div class="text-[9px] text-admin-muted truncate">{{ file.name.split('/').pop() }}</div>
              </div>
            </div>
          </div>
        </div>
      </div>

      <EmptyState v-if="!loading && mediaItems.length === 0" compact>{{ t('editor.mediaBrowser.noMedia') }}</EmptyState>
    </div>

    <!-- Footer: upload + confirm -->
    <div class="px-3 py-2 border-t border-admin-border flex items-center gap-2 shrink-0">
      <label class="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs rounded-md border border-admin-border text-admin-muted bg-admin-surface hover:bg-admin-accent-soft cursor-pointer transition-colors">
        <div class="i-carbon-upload text-sm"></div>
        {{ t('editor.mediaBrowser.upload') }}
        <input type="file" class="hidden" multiple accept="image/*,video/*" @change="handleUpload">
      </label>
      <!-- Carousel fit selector -->
      <div v-if="snippetType === 'carousel'" class="flex items-center gap-1.5">
        <span class="text-[10px] text-admin-muted">{{ t('editor.mediaBrowser.fit') }}</span>
        <div class="flex rounded border border-admin-border overflow-hidden">
          <button v-for="f in ['cover', 'contain', 'stretch', 'original']" :key="f"
            class="px-2 py-0.5 text-[10px] border-none cursor-pointer transition-colors capitalize"
            :class="carouselFit === f ? 'bg-admin-accent-soft text-admin-accent-text font-medium' : 'bg-admin-surface text-admin-muted hover:bg-admin-accent-soft'"
            @click="carouselFit = f"
          >{{ f }}</button>
        </div>
      </div>

      <div class="flex-1"></div>
      <button
        v-if="multiSelect"
        class="px-3 py-1.5 text-xs rounded-md border-none cursor-pointer transition-colors"
        :class="selectedNames.length >= (minSelect || 2)
          ? 'bg-admin-accent text-admin-accent-fg hover:bg-admin-accent'
          : 'bg-admin-border text-admin-muted cursor-not-allowed'"
        :disabled="selectedNames.length < (minSelect || 2)"
        @click="confirmMultiSelect"
      >
        {{ t('editor.mediaBrowser.insertImages', { n: selectedNames.length }) }}
      </button>
    </div>
  </div>
</template>

<style scoped>
.upload-banner { margin: 0; }
.upload-banner--below { margin-top: 10px; }
</style>
