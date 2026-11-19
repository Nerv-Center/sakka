<script setup lang="ts">
import { computed } from 'vue'
import type { LiveComparison } from '../../api/generated'
import { usePostPageI18n } from '../../composables/usePostPageI18n'
import ManagedEditorDialog from './ManagedEditorDialog.vue'
import SourceDiff from './SourceDiff.vue'

/**
 * The live post beside the saved draft. `draft` asks whether to publish or drop the draft's changes;
 * `outside` follows a change made to the published post elsewhere and asks which side to keep.
 */
/** `publishBusy` holds only the publish button, while files upload into the text. */
const props = defineProps<{ comparison: LiveComparison; mode: 'draft' | 'outside'; busy?: boolean; publishBusy?: boolean }>()
const emit = defineEmits<{ close: []; discard: []; publish: [] }>()
const { t } = usePostPageI18n()
const title = computed(() => props.mode === 'draft' ? t('compare.draftTitle') : t('compare.outsideTitle'))
</script>

<template>
  <ManagedEditorDialog :title="title" :close-label="t('dialog.close', { title: title.toLowerCase() })" wide @close="emit('close')">
    <SourceDiff :before="comparison.liveSource ?? ''" :after="comparison.draftSource" layout="columns" :before-label="t('compare.published')" :after-label="t('compare.draft')" />
    <div class="modal-actions">
      <button type="button" @click="emit('close')">{{ t('compare.cancel') }}</button>
      <button type="button" :disabled="busy" @click="emit('discard')">{{ mode === 'draft' ? t('compare.discard') : t('compare.usePublished') }}</button>
      <button type="button" class="primary" :disabled="busy || publishBusy" @click="emit('publish')">{{ mode === 'draft' ? t('compare.publish') : t('compare.publishDraft') }}</button>
    </div>
  </ManagedEditorDialog>
</template>
