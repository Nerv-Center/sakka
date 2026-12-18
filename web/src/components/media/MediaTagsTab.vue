<!-- The Tags tab of one media file: its tags as removable chips in their kind's colour, Add tag, and Rating.
     A change that fails to save stays where it is, with the reason and Retry under its field; the changes
     live in media-tags-store.ts, so they outlast this tab. -->
<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import type { MediaTag } from '@/api/media-tags'
import { useMediaFileDetailsI18n } from '@/composables/useMediaFileDetailsI18n'
import { toErrorMessage } from '@/utils/error'
import { saveFailureReason } from '@/components/media/media-save-queue'
import {
  addTag, failedChanges, loadMediaTags, mediaTagsState, releaseMediaTags, removeTag, retryChange, setRating, shownRating, shownTags,
} from '@/components/media/media-tags-store'
import KindChip from '@/components/tag-lists/KindChip.vue'
import OptionSelect from '@/components/ui/OptionSelect.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import AddTagMenu from '@/components/media/AddTagMenu.vue'

const props = defineProps<{ filename: string }>()

const { t } = useMediaFileDetailsI18n()

const loaded = ref(false)
const loadError = ref('')

const describe = (e: unknown) => saveFailureReason(e, t('mediaFileDetails.conflict'), t('mediaFileDetails.unknownError'))

const state = computed(() => loaded.value ? mediaTagsState(props.filename) : undefined)
const editable = computed(() => state.value?.can_edit === true)
const tags = computed(() => loaded.value ? shownTags(props.filename) : [])
const rating = computed(() => shownRating(props.filename))
const failures = computed(() => failedChanges(props.filename))
const tagFailures = computed(() => failures.value.filter(c => c.key !== 'rating'))
const ratingFailure = computed(() => failures.value.find(c => c.key === 'rating'))
const ratingChoices = computed(() => [
  { value: '', label: t('mediaTags.notRated') },
  ...(state.value?.rating_options ?? []).map(o => ({ value: String(o.id), label: o.name })),
])

let loadToken = 0
async function load(filename: string) {
  const token = ++loadToken
  loaded.value = false
  loadError.value = ''
  try {
    await loadMediaTags(filename)
    if (token === loadToken) loaded.value = true
  } catch (e: unknown) {
    if (token === loadToken) loadError.value = t('mediaTags.loadFailed', { reason: toErrorMessage(e, t('mediaFileDetails.unknownError')) })
  }
}

watch(() => props.filename, filename => { void load(filename) }, { immediate: true })
onBeforeUnmount(() => releaseMediaTags(props.filename))

/** The menu names the file a tag was made for, which is not always the one shown when its save returns. */
function handleAdd(tag: MediaTag, filename: string) {
  void addTag(filename, tag, describe)
}

function handleRating(value: string) {
  void setRating(props.filename, value === '' ? null : Number(value), describe)
}
</script>

<template>
  <div data-testid="media-tags-tab" class="mt-3">
    <LoadingPlaceholder v-if="!loaded && !loadError" />
    <template v-else>
      <div v-if="loadError" data-testid="media-tags-load-error" class="px-2.5 py-1.5 rounded-md text-xs bg-admin-danger-soft text-admin-danger-text">{{ loadError }}</div>
      <template v-if="loaded">
        <div class="text-[11px] font-semibold text-admin-fg mb-1">{{ t('mediaTags.tags') }}</div>
        <div class="flex flex-wrap gap-1">
          <span v-if="tags.length === 0" class="text-xs text-admin-muted">{{ t('mediaTags.noTags') }}</span>
          <KindChip
            v-for="tag in tags" :key="tag.id" data-testid="media-tag-chip" :name="tag.name" :hue="tag.hue"
            :removable="editable" @remove="removeTag(filename, tag, describe)"
          />
        </div>
        <div v-if="editable" class="mt-1.5">
          <AddTagMenu :filename="filename" :lists="state?.editable_lists ?? []" :have="tags" :on-add="handleAdd" />
        </div>
      </template>
      <div
        v-for="change in tagFailures" :key="change.key" data-testid="media-tags-error"
        class="flex items-center gap-2 mt-1.5 px-2.5 py-1.5 rounded-md text-xs bg-admin-danger-soft text-admin-danger-text"
      >
        <span>{{ t('mediaFileDetails.saveFailed', { reason: change.reason }) }}</span>
        <button
          type="button" data-testid="media-tags-retry"
          class="ml-auto shrink-0 p-0 border-0 bg-transparent text-xs text-admin-danger-text underline cursor-pointer"
          @click="retryChange(filename, change.key, describe)"
        >{{ t('mediaFileDetails.retry') }}</button>
      </div>

      <div v-if="loaded" class="mt-3">
        <div class="text-[11px] font-semibold text-admin-fg mb-1">{{ t('mediaTags.rating') }}</div>
        <OptionSelect
          :model-value="rating === null ? '' : String(rating)" :options="ratingChoices" :clearable="false"
          :disabled="!editable" :aria-label="t('mediaTags.rating')" size="sm" @update:model-value="handleRating"
        />
      </div>
      <div
        v-if="ratingFailure" data-testid="media-rating-error"
        class="flex items-center gap-2 mt-1.5 px-2.5 py-1.5 rounded-md text-xs bg-admin-danger-soft text-admin-danger-text"
      >
        <span>{{ t('mediaFileDetails.saveFailed', { reason: ratingFailure.reason }) }}</span>
        <button
          type="button" data-testid="media-rating-retry"
          class="ml-auto shrink-0 p-0 border-0 bg-transparent text-xs text-admin-danger-text underline cursor-pointer"
          @click="retryChange(filename, 'rating', describe)"
        >{{ t('mediaFileDetails.retry') }}</button>
      </div>
    </template>
  </div>
</template>
