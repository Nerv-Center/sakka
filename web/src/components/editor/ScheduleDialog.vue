<script setup lang="ts">
import { computed } from 'vue'
import { usePostPageI18n } from '@/composables/usePostPageI18n'
import ManagedEditorDialog from './ManagedEditorDialog.vue'
import { visibilityKey } from './visibility-name'

/** Asks for the publication time, as the value of a local date and time field; the host sends it. */
const props = defineProps<{ kind: 'article' | 'page' | 'note'; postTitle: string; space: string; visibility: string; busy: boolean }>()
const time = defineModel<string>({ required: true })
const emit = defineEmits<{ schedule: []; close: [] }>()
const { t } = usePostPageI18n()
const title = computed(() => t(({ article: 'publish.scheduleTitle', page: 'publish.schedulePage', note: 'publish.scheduleNote' } as const)[props.kind]))
/** A visibility the page does not know shows as stored. */
const visibilityName = computed(() => { const key = visibilityKey(props.visibility); return key ? t(key) : props.visibility })
</script>

<template>
  <ManagedEditorDialog :title="title" :close-label="t('dialog.close', { title: title.toLowerCase() })" @close="emit('close')">
    <p class="publish-article-title">{{ postTitle || t('publish.untitled') }}</p>
    <dl><div><dt>{{ t('publish.space') }}</dt><dd>{{ space }}</dd></div><div><dt>{{ t('publish.visibility') }}</dt><dd>{{ visibilityName }}</dd></div><div><dt>{{ t('publish.when') }}</dt><dd>{{ t('publish.scheduledTime') }}</dd></div></dl>
    <label>{{ t('publish.time') }}<input v-model="time" type="datetime-local" required></label>
    <div class="modal-actions"><button type="button" @click="emit('close')">{{ t('publish.cancel') }}</button><button type="button" class="primary" :disabled="busy || !time" @click="emit('schedule')">{{ t('publish.schedule') }}</button></div>
  </ManagedEditorDialog>
</template>
