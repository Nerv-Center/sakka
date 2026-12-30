<script setup lang="ts">
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import type { FontFamily } from '@/api/types'
import { uploadThemeFont, deleteThemeFont, triggerBuild } from '@/api/client'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import { toErrorMessage } from '@/utils/error'

const { t } = useI18n()

const props = defineProps<{
  families: FontFamily[]
  themeSlug: string
  readOnly: boolean
}>()

const emit = defineEmits<{
  refresh: []
  uploaded: [families: FontFamily[]]
  deleted: [filename: string]
}>()

const uploading = ref(false)
const pendingDelete = ref<string | null>(null)
const deleting = ref(false)
// Files deleted here. They leave the list at once, before it has reloaded.
const deletedFiles = ref(new Set<string>())
const listedFamilies = computed(() => props.families
  .map(family => ({ ...family, files: family.files.filter(file => !deletedFiles.value.has(file.filename)) }))
  .filter(family => family.files.length > 0))
const filePicker = ref<HTMLInputElement | null>(null)
const deleteError = ref('')
const error = ref('')
const dragOver = ref(false)

async function handleFiles(files: FileList | File[]) {
  error.value = ''
  uploading.value = true
  try {
    for (const file of files) {
      const families = await uploadThemeFont(props.themeSlug, file)
      deletedFiles.value.delete(file.name)
      emit('uploaded', families)
    }
    await triggerBuild()
    emit('refresh')
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Upload failed')
  } finally {
    uploading.value = false
  }
}

function onFileInput(e: Event) {
  const input = e.target as HTMLInputElement
  if (input.files?.length) {
    handleFiles(input.files)
    input.value = ''
  }
}

function onDrop(e: DragEvent) {
  dragOver.value = false
  if (e.dataTransfer?.files.length) {
    handleFiles(e.dataTransfer.files)
  }
}

function askDelete(filename: string) {
  deleteError.value = ''
  pendingDelete.value = filename
}

async function confirmDelete() {
  const filename = pendingDelete.value
  if (!filename) return
  deleteError.value = ''
  deleting.value = true
  try {
    await deleteThemeFont(props.themeSlug, filename)
  } catch (e: unknown) {
    deleteError.value = toErrorMessage(e, t('theme.fontManager.deleteFailed'))
    return
  } finally {
    deleting.value = false
  }
  // The file is gone, so a failed build is reported in the panel instead.
  deletedFiles.value.add(filename)
  emit('deleted', filename)
  pendingDelete.value = null
  error.value = ''
  emit('refresh')
  try {
    await triggerBuild()
  } catch (e: unknown) {
    error.value = toErrorMessage(e, t('theme.fontManager.buildFailed'))
  } finally {
    // The preview shows the built site.
    emit('refresh')
  }
}

function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(0)} KB`
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`
}
</script>

<template>
  <div class="mb-4">
    <!-- Font list -->
    <div v-if="listedFamilies.length > 0" class="mb-3">
      <div v-for="fam in listedFamilies" :key="fam.family" class="mb-2">
        <div class="text-xs font-medium text-admin-fg mb-1" :style="{ fontFamily: `'${fam.family}', sans-serif` }">
          {{ fam.family }}
        </div>
        <div class="space-y-0.5">
          <div
            v-for="file in fam.files"
            :key="file.filename"
            class="flex items-center gap-2 text-[11px] text-admin-muted py-0.5 px-2 rounded hover:bg-admin-accent-soft group"
          >
            <span class="font-mono truncate flex-1">{{ file.filename }}</span>
            <span class="text-admin-muted">{{ file.format }}</span>
            <span class="text-admin-muted">{{ file.weight }}</span>
            <span class="text-admin-muted">{{ formatSize(file.size) }}</span>
            <button
              v-if="!readOnly"
              type="button"
              class="font-delete text-admin-muted hover:text-admin-danger-text hover:bg-admin-danger-soft p-0.5 rounded opacity-0 group-hover:opacity-100 focus-visible:opacity-100 transition-all"
              :aria-label="t('theme.fontManager.deleteFile', { filename: file.filename })"
              @click="askDelete(file.filename)"
            >
              <svg class="w-3 h-3" viewBox="0 0 20 20" fill="currentColor">
                <path fill-rule="evenodd" d="M8.75 1A2.75 2.75 0 006 3.75v.443c-.795.077-1.584.176-2.365.298a.75.75 0 10.23 1.482l.149-.022.841 10.518A2.75 2.75 0 007.596 19h4.807a2.75 2.75 0 002.742-2.53l.841-10.52.149.023a.75.75 0 00.23-1.482A41.03 41.03 0 0014 4.193V3.75A2.75 2.75 0 0011.25 1h-2.5z" clip-rule="evenodd" />
              </svg>
            </button>
          </div>
        </div>
      </div>
    </div>

    <!-- Upload area -->
    <div
      v-if="!readOnly"
      class="border border-dashed rounded-md p-3 text-center transition-colors"
      :class="dragOver ? 'border-admin-accent bg-admin-accent-soft' : 'border-admin-border hover:border-admin-muted'"
      @dragover.prevent="dragOver = true"
      @dragleave="dragOver = false"
      @drop.prevent="onDrop"
    >
      <label class="font-picker relative cursor-pointer text-xs text-admin-muted hover:text-admin-fg">
        <span v-if="uploading">{{ t('theme.fontManager.uploading') }}</span>
        <span v-else>
          {{ t('theme.fontManager.dropOrBrowse') }}
          <span class="text-admin-accent underline">{{ t('theme.fontManager.browse') }}</span>
        </span>
        <input
          ref="filePicker"
          type="file"
          accept=".woff2"
          multiple
          class="sr-only"
          :disabled="uploading"
          @change="onFileInput"
        >
      </label>
      <div class="text-[10px] text-admin-muted mt-1">{{ t('theme.fontManager.hint') }}</div>
    </div>

    <!-- Error -->
    <div v-if="error" role="alert" class="mt-2 text-xs text-admin-danger-text bg-admin-danger-soft px-2 py-1 rounded">
      {{ error }}
    </div>

    <ConfirmModal
      v-if="pendingDelete"
      :title="t('theme.fontManager.deleteTitle', { filename: pendingDelete })"
      :details="[t('theme.fontManager.deleteLost', { theme: themeSlug }), t('theme.fontManager.permanent')]"
      :confirm-label="t('common.delete')"
      :loading="deleting"
      :dismissible="!deleting"
      :fallback-focus="() => filePicker"
      @confirm="confirmDelete"
      @cancel="pendingDelete = null"
    >
      <template #content>
        <ErrorBanner v-if="deleteError" role="alert" :message="deleteError" :dismissible="false" class="mt-3" />
      </template>
    </ConfirmModal>
  </div>
</template>

<style scoped>
.font-picker:has(:focus-visible) { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
/* Without hover there is no other way to find the button. */
@media (hover: none) {
  .font-delete { opacity: 1; }
}
</style>
