<script setup lang="ts">
import { ref, computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { FontFamily } from '@/api/types'
import { uploadThemeFont, deleteThemeFont, triggerBuild } from '@/api/client'
import { toErrorMessage } from '@/utils/error'

const { t } = useI18n()

const props = defineProps<{
  families: FontFamily[]
  themeSlug: string
  readOnly: boolean
}>()

const emit = defineEmits<{
  refresh: []
}>()

const uploading = ref(false)
const deleting = ref('')
const error = ref('')
const dragOver = ref(false)

const totalFiles = computed(() =>
  props.families.reduce((sum, f) => sum + f.files.length, 0)
)

async function handleFiles(files: FileList | File[]) {
  error.value = ''
  uploading.value = true
  try {
    for (const file of files) {
      await uploadThemeFont(props.themeSlug, file)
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

async function removeFont(filename: string) {
  if (!confirm(t('theme.fontManager.confirmDelete', { filename }))) return
  error.value = ''
  deleting.value = filename
  try {
    await deleteThemeFont(props.themeSlug, filename)
    await triggerBuild()
    emit('refresh')
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Delete failed')
  } finally {
    deleting.value = ''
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
    <div v-if="families.length > 0" class="mb-3">
      <div v-for="fam in families" :key="fam.family" class="mb-2">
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
              class="text-admin-muted hover:text-red-500 opacity-0 group-hover:opacity-100 transition-all"
              :disabled="deleting === file.filename"
              @click="removeFont(file.filename)"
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
      <label class="cursor-pointer text-xs text-admin-muted hover:text-admin-fg">
        <span v-if="uploading">{{ t('theme.fontManager.uploading') }}</span>
        <span v-else>
          {{ t('theme.fontManager.dropOrBrowse') }}
          <span class="text-admin-accent underline">{{ t('theme.fontManager.browse') }}</span>
        </span>
        <input
          type="file"
          accept=".woff2"
          multiple
          class="hidden"
          :disabled="uploading"
          @change="onFileInput"
        >
      </label>
      <div class="text-[10px] text-admin-muted mt-1">{{ t('theme.fontManager.hint') }}</div>
    </div>

    <!-- Error -->
    <div v-if="error" class="mt-2 text-xs text-red-600 bg-red-50 px-2 py-1 rounded">
      {{ error }}
    </div>
  </div>
</template>
