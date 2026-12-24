<script setup lang="ts">
import { computed, useId } from 'vue'
import { usePublicationClock } from '@/composables/usePublicationClock'
import { usePostPageI18n } from '@/composables/usePostPageI18n'
import ManagedEditorDialog from './ManagedEditorDialog.vue'
import { visibilityKey } from './visibility-name'

/** Asks for the publication time, as the value of a local date and time field; the host sends it. */
const props = defineProps<{ kind: 'article' | 'page' | 'note'; postTitle: string; space: string; visibility: string; busy: boolean }>()
const time = defineModel<string>({ required: true })
const emit = defineEmits<{ schedule: []; close: [] }>()
const { t } = usePostPageI18n()
const title = computed(() => t(({ article: 'publish.scheduleTitle', page: 'publish.schedulePage', note: 'publish.scheduleNote' } as const)[props.kind]))
/**
 * The server takes only a time that is still to come, so the minute that has begun has passed. The hosts send what
 * `new Date` makes of the field, and the same is compared here.
 */
const instant = computed(() => new Date(time.value).getTime())
const now = usePublicationClock(() => [{ draft: false, publish_at: Number.isNaN(instant.value) ? undefined : new Date(instant.value).toISOString() }])
const passed = computed(() => instant.value <= now.value)
const passedId = useId()
/** A visibility the page does not know shows as stored. */
const visibilityName = computed(() => { const key = visibilityKey(props.visibility); return key ? t(key) : props.visibility })
</script>

<template>
  <ManagedEditorDialog :title="title" :close-label="t('dialog.close', { title: title.toLowerCase() })" @close="emit('close')">
    <p class="publish-article-title">{{ postTitle || t('publish.untitled') }}</p>
    <dl><div><dt>{{ t('publish.space') }}</dt><dd>{{ space }}</dd></div><div><dt>{{ t('publish.visibility') }}</dt><dd>{{ visibilityName }}</dd></div><div><dt>{{ t('publish.when') }}</dt><dd>{{ t('publish.scheduledTime') }}</dd></div></dl>
    <label>{{ t('publish.time') }}<input v-model="time" type="datetime-local" required :aria-invalid="passed || undefined" :aria-describedby="passed ? passedId : undefined"></label>
    <p v-if="passed" :id="passedId" class="field-error time-passed" role="alert">{{ t('publish.timePassed') }}</p>
    <div class="modal-actions"><button type="button" @click="emit('close')">{{ t('publish.cancel') }}</button><button type="button" class="primary" :disabled="busy || !time || passed" @click="emit('schedule')">{{ t('publish.schedule') }}</button></div>
  </ManagedEditorDialog>
</template>

<style scoped>
.time-passed { margin: 8px 0 0; font-size: 12px; }
</style>
