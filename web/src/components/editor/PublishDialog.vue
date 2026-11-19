<script setup lang="ts">
import { ref } from 'vue'
import { usePostPageI18n } from '../../composables/usePostPageI18n'
import ManagedEditorDialog from './ManagedEditorDialog.vue'

/** Publishes the saved draft with an optional version note; the host sends it. */
defineProps<{ title: string; postTitle: string; busy: boolean }>()
const emit = defineEmits<{ publish: [note: string]; close: [] }>()
const { t } = usePostPageI18n()
const note = ref('')
</script>

<template>
  <ManagedEditorDialog :title="title" :close-label="t('dialog.close', { title: title.toLowerCase() })" @close="emit('close')">
    <p class="publish-article-title">{{ postTitle }}</p>
    <label>{{ t('publish.note') }}<textarea v-model="note" rows="3" maxlength="500"></textarea></label>
    <div class="modal-actions">
      <button type="button" @click="emit('close')">{{ t('publish.cancel') }}</button>
      <button type="button" class="primary" :disabled="busy" @click="emit('publish', note)">{{ t('publish.publish') }}</button>
    </div>
  </ManagedEditorDialog>
</template>
