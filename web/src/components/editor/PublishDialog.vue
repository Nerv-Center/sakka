<script setup lang="ts">
import { ref } from 'vue'
import { usePostPageI18n } from '../../composables/usePostPageI18n'
import ManagedEditorDialog from './ManagedEditorDialog.vue'

/**
 * Publishes the saved draft with an optional version note; the host sends it. `audience` is given for a post
 * that was never published: its space and visibility show above the note for the author to approve.
 */
defineProps<{ title: string; postTitle: string; busy: boolean; audience?: { space: string; visibility: string } }>()
const emit = defineEmits<{ publish: [note: string]; close: [] }>()
const { t } = usePostPageI18n()
const note = ref('')
const visibilityKeys: Record<string, 'settings.public' | 'settings.unlisted' | 'settings.private'> = { public: 'settings.public', unlisted: 'settings.unlisted', private: 'settings.private' }
/** The visibility's name; a value the page does not know shows as stored. */
function visibilityName(value: string) { const key = visibilityKeys[value]; return key ? t(key) : value }
</script>

<template>
  <ManagedEditorDialog :title="title" :close-label="t('dialog.close', { title: title.toLowerCase() })" @close="emit('close')">
    <p class="publish-article-title">{{ postTitle }}</p>
    <template v-if="audience">
      <dl><div><dt>{{ t('publish.space') }}</dt><dd>{{ audience.space }}</dd></div><div><dt>{{ t('publish.visibility') }}</dt><dd>{{ visibilityName(audience.visibility) }}</dd></div><div><dt>{{ t('publish.when') }}</dt><dd>{{ t('publish.now') }}</dd></div></dl>
      <p class="publish-audience">{{ audience.visibility === 'public' ? t('publish.publicNote') : audience.visibility === 'unlisted' ? t('publish.unlistedNote') : t('publish.privateNote') }}</p>
    </template>
    <label>{{ t('publish.note') }}<textarea v-model="note" rows="3" maxlength="500"></textarea></label>
    <div class="modal-actions">
      <button type="button" @click="emit('close')">{{ t('publish.cancel') }}</button>
      <button type="button" class="primary" :disabled="busy" @click="emit('publish', note)">{{ t('publish.publish') }}</button>
    </div>
  </ManagedEditorDialog>
</template>
