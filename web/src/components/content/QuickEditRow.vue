<script setup lang="ts">
import { ref, computed, onMounted, useId } from 'vue'
import { useI18n } from 'vue-i18n'
import type { PostEntry, UpdatePost, TagInfo } from '@/api/types'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import PublicationDateInput from '@/components/ui/PublicationDateInput.vue'
import LicensePicker from '@/components/ui/LicensePicker.vue'
import { isPublicationDateValid } from '@/utils/publication-date'
import { isDraft } from '@/utils/post-status'

const { t } = useI18n()

const props = defineProps<{
  post: PostEntry
  allTags: TagInfo[]
  saving: boolean
  /** Why the last save failed, and whether sending the same edit again can succeed. */
  error?: { message: string; retry: boolean } | null
  colspan: number
  /** Name of the license a post without its own license gets. */
  defaultLicense: string
}>()

const emit = defineEmits<{
  save: [data: UpdatePost]
  cancel: []
}>()

// Local editable copies
const editTitle = ref(props.post.title)
const editSummary = ref(props.post.summary ?? '')
const editTags = ref<string[]>([...props.post.tags])
// A published post with a saved change is not a draft, though its `draft` flag says so.
const wasDraft = isDraft(props.post)
const editDraft = ref(wasDraft)
const editSticky = ref(props.post.sticky)
const editDate = ref(props.post.date)
const editLicense = ref(props.post.license ?? '')

const titleInput = ref<HTMLInputElement | null>(null)
const id = useId()
// The user may change only the title and the draft state.
const limited = computed(() => props.post.limited_editing === true)

const tagOptions = computed(() => props.allTags.map(tag => ({ name: tag.name, count: tag.count })))
const canSave = computed(() => editTitle.value.trim().length > 0 && !props.saving && isPublicationDateValid(editDate.value))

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
  if (editDraft.value !== wasDraft) {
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
  if (!canSave.value) return
  const payload = buildPayload()
  if (!payload) {
    emit('cancel')
    return
  }
  emit('save', payload)
}

function handleKeydown(e: KeyboardEvent) {
  if (props.saving || e.defaultPrevented) return
  if (e.key === 'Escape') {
    e.stopPropagation()
    emit('cancel')
  } else if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) {
    e.preventDefault()
    if (canSave.value) handleSave()
  }
}

onMounted(() => titleInput.value?.focus())
</script>

<template>
  <tr class="quick-edit-row">
    <td :colspan="colspan">
      <form class="quick-edit-form" :aria-label="t('content.postTable.quickEditTitle')" :aria-busy="saving" @submit.prevent="handleSave" @keydown="handleKeydown">
        <fieldset :disabled="saving" class="quick-edit-fields">
          <label class="quick-field" :for="`${id}-title`">{{ t('content.quickEditRow.labelTitle') }}
            <input :id="`${id}-title`" ref="titleInput" v-model="editTitle" :aria-label="t('content.quickEditRow.labelTitle')" type="text" required>
          </label>
          <label class="quick-field" :for="`${id}-summary`">{{ t('content.quickEditRow.labelSummary') }}
            <input :id="`${id}-summary`" v-model="editSummary" type="text" :disabled="limited" :placeholder="t('content.quickEditRow.summaryPlaceholder')">
          </label>
          <div class="quick-field quick-tags">
            <span>{{ t('content.quickEditRow.labelTags') }}</span>
            <SearchSelect v-model="editTags" :options="tagOptions" label-key="name" value-key="name" secondary-key="count" :aria-label="t('content.quickEditRow.labelTags')" :placeholder="t('content.quickEditRow.tagPlaceholder')" multiple creatable full-width :disabled="saving || limited" />
          </div>
          <PublicationDateInput v-model="editDate" :disabled="limited" />
          <div class="quick-toggles">
            <label>{{ t('content.quickEditRow.labelDraft') }}<ToggleSwitch v-model="editDraft" :aria-label="t('content.quickEditRow.labelDraft')" color="amber" :disabled="saving" /></label>
            <label>{{ t('content.quickEditRow.labelSticky') }}<ToggleSwitch v-model="editSticky" :aria-label="t('content.quickEditRow.labelSticky')" :disabled="saving || limited" /></label>
          </div>
          <div class="quick-field"><span :id="`${id}-license`">{{ t('content.quickEditRow.labelLicense') }}</span><LicensePicker v-model="editLicense" :aria-labelledby="`${id}-license`" size="small" :placeholder="t('content.quickEditRow.licenseDefault', { value: defaultLicense })" :disabled="saving || limited" /></div>
        </fieldset>
        <div v-if="error" class="quick-error" role="alert"><span class="i-carbon-warning" aria-hidden="true" />{{ error.message }}</div>
        <div class="quick-actions">
          <router-link :to="`/write/${post.space}/${post.category}/${post.slug}`" :tabindex="saving ? -1 : undefined" :aria-disabled="saving || undefined" @click="saving && $event.preventDefault()">{{ t('content.quickEditRow.openFullEditor') }}</router-link>
          <button type="button" class="btn-secondary" :disabled="saving" @click="emit('cancel')">{{ t('content.quickEditRow.cancel') }}</button>
          <button type="submit" class="btn-primary" :disabled="!canSave">{{ saving ? t('content.quickEditRow.saving') : error?.retry ? t('content.quickEditRow.retry') : t('content.quickEditRow.save') }}</button>
        </div>
      </form>
    </td>
  </tr>
</template>

<style scoped>
.quick-edit-row > td { padding: 0; }
.quick-edit-form { padding: 18px; border-left: 3px solid var(--admin-accent); background: var(--admin-accent-soft); color: var(--admin-fg); font-size: 12px; }
.quick-edit-fields { display: grid; grid-template-columns: 1fr 1fr; gap: 14px 18px; min-width: 0; border: 0; margin: 0; padding: 0; }
.quick-field { display: flex; flex-direction: column; gap: 6px; min-width: 0; color: var(--admin-muted); }
.quick-field > input { min-width: 0; width: 100%; min-height: 36px; padding: 6px 10px; border: 1px solid var(--admin-border); border-radius: 6px; background: var(--admin-surface); color: var(--admin-fg); font-size: 13px; }
.quick-field > input:disabled { background: var(--admin-bg); }
.quick-field :deep(.select-trigger) { min-height: 36px; }
.quick-field :deep(> div), .quick-field :deep(.select-trigger) { max-width: 100%; }
.quick-tags { grid-column: 1 / -1; }
.quick-toggles { display: flex; align-items: end; gap: 22px; padding-bottom: 6px; }
.quick-toggles label { display: flex; align-items: center; gap: 8px; }
.quick-actions { display: flex; align-items: center; justify-content: end; flex-wrap: wrap; gap: 10px; margin-top: 18px; }
.quick-actions a { color: var(--admin-accent); text-decoration: none; margin-right: auto; }
.quick-actions a:hover { text-decoration: underline; }
.quick-error { display: flex; align-items: center; gap: 8px; padding: 10px 12px; border: 1px solid var(--admin-danger); border-radius: 6px; color: var(--admin-danger-text); margin-top: 14px; }
.quick-edit-form :focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
@container post-table (max-width: 660px) {
  .quick-edit-row, .quick-edit-row > td { display: block; width: 100%; }
  .quick-edit-fields { grid-template-columns: minmax(0, 1fr); }
  .quick-edit-form { padding: 16px; }
  .quick-field > input, .quick-actions button { min-height: 44px; }
  .quick-toggles { min-height: 44px; align-items: center; }
  .quick-actions a { flex-basis: 100%; min-height: 36px; display: flex; align-items: center; }
}
</style>
