<script setup lang="ts">
import { ref, computed, onMounted, onUnmounted } from 'vue'
import { useI18n } from 'vue-i18n'
import type { PostEntry, UpdatePost, TagInfo } from '@/api/types'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import DateInput from '@/components/ui/DateInput.vue'
import LicensePicker from '@/components/ui/LicensePicker.vue'

const { t } = useI18n()

const props = defineProps<{
  post: PostEntry
  allTags: TagInfo[]
  saving: boolean
}>()

const emit = defineEmits<{
  save: [data: UpdatePost]
  cancel: []
}>()

// Local editable copies
const editTitle = ref(props.post.title)
const editSummary = ref(props.post.summary ?? '')
const editTags = ref<string[]>([...props.post.tags])
const editDraft = ref(props.post.draft)
const editSticky = ref(props.post.sticky)
const editDate = ref(props.post.date)
const editLicense = ref(props.post.license ?? '')

const canSave = computed(() => editTitle.value.trim().length > 0 && !props.saving)

function buildPayload(): UpdatePost | null {
  const data: UpdatePost = {}
  let changed = false

  if (editTitle.value.trim() !== props.post.title) {
    data.title = editTitle.value.trim()
    changed = true
  }
  const newSummary = editSummary.value.trim()
  const oldSummary = props.post.summary ?? ''
  if (newSummary !== oldSummary) {
    data.summary = newSummary
    changed = true
  }
  if (JSON.stringify(editTags.value) !== JSON.stringify(props.post.tags)) {
    data.tags = editTags.value
    changed = true
  }
  if (editDraft.value !== props.post.draft) {
    data.draft = editDraft.value
    changed = true
  }
  if (editSticky.value !== props.post.sticky) {
    data.sticky = editSticky.value
    changed = true
  }
  if (editDate.value !== props.post.date) {
    data.date = editDate.value
    changed = true
  }
  const newLicense = editLicense.value || ''
  const oldLicense = props.post.license ?? ''
  if (newLicense !== oldLicense) {
    data.license = newLicense
    changed = true
  }

  return changed ? data : null
}

function handleSave() {
  const payload = buildPayload()
  if (!payload) {
    emit('cancel')
    return
  }
  emit('save', payload)
}

function handleKeydown(e: KeyboardEvent) {
  if (e.key === 'Escape') {
    emit('cancel')
  } else if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) {
    e.preventDefault()
    if (canSave.value) handleSave()
  }
}

onMounted(() => document.addEventListener('keydown', handleKeydown))
onUnmounted(() => document.removeEventListener('keydown', handleKeydown))
</script>

<template>
  <tr>
    <td colspan="7" class="p-0">
      <div class="px-5 py-3 bg-admin-accent-soft border-l-2 border-admin-accent space-y-3">
        <!-- Row 1: Title + Summary -->
        <div class="flex gap-3">
          <div class="flex-1 flex flex-col gap-1">
            <label class="text-xs font-medium text-admin-muted">{{ t('content.quickEditRow.labelTitle') }}</label>
            <input
              v-model="editTitle"
              type="text"
              class="w-full text-sm px-2.5 py-1.5 rounded-md border border-admin-border bg-admin-surface text-admin-fg outline-none focus:border-admin-accent"
            >
          </div>
          <div class="flex-1 flex flex-col gap-1">
            <label class="text-xs font-medium text-admin-muted">{{ t('content.quickEditRow.labelSummary') }}</label>
            <input
              v-model="editSummary"
              type="text"
              :placeholder="t('content.quickEditRow.summaryPlaceholder')"
              class="w-full text-sm px-2.5 py-1.5 rounded-md border border-admin-border bg-admin-surface text-admin-fg outline-none focus:border-admin-accent placeholder:text-admin-muted"
            >
          </div>
        </div>

        <!-- Row 2: Tags -->
        <div class="flex flex-col gap-1">
          <label class="text-xs font-medium text-admin-muted">{{ t('content.quickEditRow.labelTags') }}</label>
          <SearchSelect
            v-model="editTags"
            :options="(allTags as unknown as Record<string, string | number | boolean | null | undefined>[])"
            label-key="name"
            value-key="name"
            secondary-key="count"
            :placeholder="t('content.quickEditRow.tagPlaceholder')"
            :multiple="true"
            :creatable="true"
          />
        </div>

        <!-- Row 3: Date + Toggles + Actions -->
        <div class="flex items-end gap-4">
          <div class="flex flex-col gap-1">
            <label class="text-xs font-medium text-admin-muted">{{ t('content.quickEditRow.labelDate') }}</label>
            <DateInput v-model="editDate" />
          </div>

          <div class="flex items-center gap-2">
            <label class="text-xs font-medium text-admin-muted">{{ t('content.quickEditRow.labelDraft') }}</label>
            <ToggleSwitch v-model="editDraft" color="amber" />
          </div>

          <div class="flex items-center gap-2">
            <label class="text-xs font-medium text-admin-muted">{{ t('content.quickEditRow.labelSticky') }}</label>
            <ToggleSwitch v-model="editSticky" />
          </div>

          <div class="flex flex-col gap-1 w-48">
            <label class="text-xs font-medium text-admin-muted">{{ t('content.quickEditRow.labelLicense') }}</label>
            <LicensePicker v-model="editLicense" size="small" :placeholder="t('content.quickEditRow.licenseDefault')" />
          </div>

          <div class="flex-1"></div>

          <router-link
            :to="`/editor/${post.space}/${post.category}/${post.slug}`"
            class="text-xs text-admin-accent hover:text-admin-accent no-underline"
          >
            {{ t('content.quickEditRow.openFullEditor') }}
          </router-link>

          <button class="btn-secondary" @click="emit('cancel')">
            {{ t('content.quickEditRow.cancel') }}
          </button>
          <button
            class="btn-primary"
            :disabled="!canSave"
            @click="handleSave"
          >
            {{ saving ? t('content.quickEditRow.saving') : t('content.quickEditRow.save') }}
          </button>
        </div>
      </div>
    </td>
  </tr>
</template>
