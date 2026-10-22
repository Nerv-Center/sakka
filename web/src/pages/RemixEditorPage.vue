<script setup lang="ts">
import { ref, computed, onMounted } from 'vue'
import { useRoute } from 'vue-router'
import { listRemixesForFile, createRemix, updateRemix, deleteRemix, getRemixUsage } from '@/api/client'
import type { Remix, RemixUsage } from '@/api/types'
import { toErrorMessage } from '@/utils/error'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import { useConfirmAction } from '@/composables/useConfirmAction'
import { useI18n } from 'vue-i18n'

const { t } = useI18n()
const route = useRoute()
const filename = decodeURIComponent(route.params.filename as string)

const loading = ref(true)
const error = ref('')
const remixes = ref<Remix[]>([])
const selectedId = ref<number | null>(null)
const saving = ref(false)
const saved = ref(false)
const usageMap = ref<Record<number, RemixUsage>>({})

// Editable state for the selected remix
const editLabel = ref('')
const editFocal = ref('50% 50%')

onMounted(async () => {
  try {
    remixes.value = await listRemixesForFile(filename)
    if (remixes.value.length > 0) {
      selectRemix(remixes.value[0]!)
    }
    // Load usage for all remixes
    for (const r of remixes.value) {
      usageMap.value[r.id] = await getRemixUsage(r.id)
    }
  } catch (e: unknown) {
    error.value = toErrorMessage(e, t('pages.remixEditorPage.loadFailed'))
  } finally {
    loading.value = false
  }
})

function selectRemix(remix: Remix) {
  selectedId.value = remix.id
  editLabel.value = remix.label
  const transforms = JSON.parse(remix.transforms || '{}')
  editFocal.value = transforms.focal || '50% 50%'
}

async function handleImageClick(event: MouseEvent) {
  const target = event.currentTarget as HTMLElement
  const rect = target.getBoundingClientRect()
  const x = Math.round(((event.clientX - rect.left) / rect.width) * 100)
  const y = Math.round(((event.clientY - rect.top) / rect.height) * 100)
  editFocal.value = `${x}% ${y}%`
}

async function saveRemix() {
  if (!selectedId.value) return
  saving.value = true
  error.value = ''
  try {
    const updated = await updateRemix(selectedId.value, {
      label: editLabel.value,
      transforms: { focal: editFocal.value },
    })
    // Update in list
    const idx = remixes.value.findIndex(r => r.id === updated.id)
    if (idx >= 0) remixes.value[idx] = updated
    saved.value = true
    setTimeout(() => { saved.value = false }, 2000)
  } catch (e: unknown) {
    error.value = toErrorMessage(e, t('pages.remixEditorPage.saveFailed'))
  } finally {
    saving.value = false
  }
}

async function createNew() {
  error.value = ''
  try {
    const remix = await createRemix({
      filename,
      label: t('pages.remixEditorPage.defaultLabel'),
      transforms: { focal: '50% 50%' },
    })
    remixes.value.push(remix)
    selectRemix(remix)
    usageMap.value[remix.id] = { spaces: [] }
  } catch (e: unknown) {
    error.value = toErrorMessage(e, t('pages.remixEditorPage.createFailed'))
  }
}

const deleteAction = useConfirmAction<Remix>()

async function executeDelete() {
  await deleteAction.execute(async (remix) => {
    await deleteRemix(remix.id)
    remixes.value = remixes.value.filter(r => r.id !== remix.id)
    delete usageMap.value[remix.id]
    if (selectedId.value === remix.id) {
      selectedId.value = remixes.value[0]?.id ?? null
      if (selectedId.value) selectRemix(remixes.value[0]!)
    }
  })
}

// Parse focal point for crosshair positioning
const focalX = computed(() => {
  const match = editFocal.value.match(/^(\d+)%/)
  return match ? parseInt(match[1]!) : 50
})
const focalY = computed(() => {
  const match = editFocal.value.match(/\s(\d+)%/)
  return match ? parseInt(match[1]!) : 50
})

const saveLabel = computed(() => saving.value ? t('pages.remixEditorPage.saving') : saved.value ? t('pages.remixEditorPage.saved') : t('pages.remixEditorPage.save'))
</script>

<template>
  <div class="remix-editor h-full flex flex-col">
    <!-- Top bar -->
    <div class="flex flex-wrap items-center justify-between gap-2 px-4 py-2.5 border-b border-admin-border flex-shrink-0">
      <div class="flex items-center gap-3 min-w-0">
        <router-link to="/media" class="back-link text-admin-muted hover:text-admin-fg transition-colors" :aria-label="t('pages.remixEditorPage.backToMedia')">
          <span class="i-carbon-arrow-left text-lg" aria-hidden="true" />
        </router-link>
        <span class="text-sm font-medium text-admin-fg min-w-0 break-words">{{ t('pages.remixEditorPage.topBarTitle', { filename }) }}</span>
      </div>
      <div class="flex items-center gap-2 ml-auto">
        <button class="btn-secondary text-xs whitespace-nowrap" @click="createNew">
          <span class="i-carbon-add mr-1" />{{ t('pages.remixEditorPage.newRemix') }}
        </button>
        <button v-if="selectedId" class="btn-primary text-xs whitespace-nowrap" :disabled="saving" @click="saveRemix">
          {{ saveLabel }}
        </button>
      </div>
    </div>

    <div v-if="loading" class="flex-1 flex items-center justify-center">
      <LoadingPlaceholder />
    </div>

    <div v-else class="remix-body flex-1 overflow-hidden flex">
      <!-- Main: image preview with focal point -->
      <div class="remix-preview flex-1 overflow-y-auto p-6 flex items-start justify-center">
        <ErrorBanner v-if="error" :message="error" dismissible @dismiss="error = ''" class="mb-4 w-full max-w-xl" />

        <div v-if="!selectedId" class="text-center text-admin-muted mt-20">
          <p class="text-sm">{{ t('pages.remixEditorPage.noRemixesYet') }}</p>
          <button class="btn-primary text-xs mt-3" @click="createNew">{{ t('pages.remixEditorPage.createFirstRemix') }}</button>
        </div>

        <div v-else class="relative inline-block cursor-crosshair select-none" @click="handleImageClick">
          <img
            :src="`/media/${filename}`"
            class="max-w-full max-h-[70vh] rounded-lg"
            :style="{ objectPosition: editFocal }"
            draggable="false"
          >
          <!-- Crosshair -->
          <div
            class="absolute w-6 h-6 -translate-x-1/2 -translate-y-1/2 pointer-events-none"
            :style="{ left: focalX + '%', top: focalY + '%' }"
          >
            <div class="absolute inset-0 rounded-full border-2 border-white shadow-lg"></div>
            <div class="absolute inset-[3px] rounded-full border border-black/30"></div>
          </div>
          <!-- Crosshair lines -->
          <div
            class="absolute top-0 bottom-0 w-px bg-white/30 pointer-events-none"
            :style="{ left: focalX + '%' }"
          />
          <div
            class="absolute left-0 right-0 h-px bg-white/30 pointer-events-none"
            :style="{ top: focalY + '%' }"
          />
        </div>
      </div>

      <!-- Sidebar: remix list + settings, once the image has a remix -->
      <div v-if="remixes.length > 0" class="remix-panels w-64 flex-shrink-0 border-l border-admin-border overflow-y-auto p-4 space-y-4">
        <SectionCard :title="t('pages.remixEditorPage.remixesTitle')">
          <div class="space-y-1">
            <div
              v-for="remix in remixes" :key="remix.id"
              class="remix-row flex items-center pr-2 rounded transition-colors"
              :class="remix.id === selectedId ? 'bg-admin-rail-accent-soft text-admin-fg' : 'text-admin-muted hover:text-admin-fg hover:bg-admin-accent-soft'"
            >
              <button
                class="remix-select flex-1 min-w-0 flex items-center px-2 py-1.5 rounded text-left text-sm"
                :aria-current="remix.id === selectedId ? 'true' : undefined"
                @click="selectRemix(remix)"
              >
                <span class="truncate">{{ remix.label || t('pages.remixEditorPage.untitled') }}</span>
              </button>
              <button
                class="remix-delete text-admin-muted hover:text-red-400 p-0.5 flex-shrink-0"
                :aria-label="t('pages.remixEditorPage.deleteRemix')"
                @click="deleteAction.request(remix)"
              >
                <span class="i-carbon-close text-xs" aria-hidden="true" />
              </button>
            </div>
          </div>
        </SectionCard>

        <SectionCard v-if="selectedId" :title="t('pages.remixEditorPage.settingsTitle')">
          <div class="space-y-3 text-sm">
            <div>
              <label class="block text-xs text-admin-muted mb-1">{{ t('pages.remixEditorPage.labelLabel') }}</label>
              <input v-model="editLabel" type="text" class="input-base w-full text-sm" :placeholder="t('pages.remixEditorPage.placeholderLabel')">
            </div>
            <div>
              <label class="block text-xs text-admin-muted mb-1">{{ t('pages.remixEditorPage.labelFocalPoint') }}</label>
              <div class="text-xs text-admin-fg font-mono">{{ editFocal }}</div>
              <button
                class="text-xs text-admin-muted hover:text-admin-fg mt-1"
                @click="editFocal = '50% 50%'"
              >{{ t('pages.remixEditorPage.resetToCenter') }}</button>
            </div>
          </div>
        </SectionCard>

        <SectionCard v-if="selectedId && usageMap[selectedId]" :title="t('pages.remixEditorPage.usedByTitle')">
          <div v-if="usageMap[selectedId]!.spaces.length === 0" class="text-xs text-admin-muted">
            {{ t('pages.remixEditorPage.notUsedByAnySpace') }}
          </div>
          <div v-else class="space-y-1">
            <div v-for="slug in usageMap[selectedId]!.spaces" :key="slug" class="text-xs text-admin-muted">
              <span class="i-carbon-folder text-admin-muted mr-1" />
              <router-link :to="`/s/${slug}`" class="hover:text-admin-fg">{{ slug }}</router-link>
            </div>
          </div>
        </SectionCard>
      </div>
    </div>
  </div>

  <ConfirmModal
    v-if="deleteAction.pending.value"
    :title="t('pages.remixEditorPage.deleteRemixTitle')"
    :message="t('pages.remixEditorPage.deleteRemixMsg')"
    :confirm-label="t('pages.remixEditorPage.delete')"
    variant="danger"
    @confirm="executeDelete"
    @cancel="deleteAction.cancel"
  />
</template>

<style scoped>
/* Below 800px of editor width, where the page editors also switch layout,
   the panels move under the photo and the editor scrolls as one column. */
.remix-editor { container: remix-editor / inline-size; }

@container remix-editor (max-width: 800px) {
  .remix-body { flex-direction: column; overflow-y: auto; }
  .remix-preview { flex: none; overflow: visible; }
  .remix-panels { width: auto; border-left-width: 0; border-top-width: 1px; overflow: visible; }

  /* 44px touch targets, as in the block page editor. The back link and the
     delete buttons hold only an icon, so they are flex boxes that centre it. */
  button, input, .back-link { min-height: 44px; }
  .back-link, .remix-delete { min-width: 44px; display: inline-flex; align-items: center; justify-content: center; }
}

/* The button focus ring from uno.config.ts, drawn inside the remix rows'
   buttons so it stays within the row and does not touch the rows above and below. */
.remix-select:focus-visible, .remix-delete:focus-visible { outline-offset: -2px; }
</style>
