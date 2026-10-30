<script setup lang="ts">
import { ref } from 'vue'
import type { PostEditableMetadata } from '../../editor/visual/document-types'
import type { PostSchedule } from '../../editor/visual/save-flight'
import ManagedEditorDialog from './ManagedEditorDialog.vue'
const props = defineProps<{ metadata: PostEditableMetadata; slug: string; category: string; categories: { slug: string; name: string }[]; schedule?: PostSchedule | null; saved: boolean; busy?: boolean }>()
const emit = defineEmits<{ close: []; apply: [value: { slug: string; category: string; metadata: Partial<PostEditableMetadata> }]; schedule: []; cancelSchedule: []; versions: []; delete: [] }>()
const slug = ref(props.slug), category = ref(props.category), tags = ref(props.metadata.tags.join(', ')), visibility = ref(props.metadata.visibility), byline = ref(props.metadata.byline), date = ref(props.metadata.date)
function apply() { emit('apply', { slug: slug.value, category: category.value, metadata: { tags: tags.value.split(',').map(value => value.trim()).filter(Boolean), visibility: visibility.value, byline: byline.value, date: date.value } }) }
</script>
<template>
  <ManagedEditorDialog title="Article settings" @close="emit('close')">
    <form @submit.prevent="apply">
      <label>Slug<input v-model="slug" required></label>
      <label v-if="categories.length > 1">Category<select v-model="category"><option v-for="item in categories" :key="item.slug" :value="item.slug">{{ item.name }}</option></select></label>
      <label>Tags<input v-model="tags"></label>
      <label>Byline<input v-model="byline"></label>
      <label>Date<input v-model="date" type="date"></label>
      <label>Visibility<select v-model="visibility"><option value="public">Public</option><option value="unlisted">Unlisted</option><option value="private">Private</option></select></label>
      <div class="settings-links">
        <button type="button" :disabled="busy" @click="emit('schedule')">{{ schedule && schedule.state !== 'cancelled' ? 'Reschedule' : 'Schedule' }}</button>
        <button v-if="schedule?.state === 'waiting' || schedule?.state === 'blocked'" type="button" :disabled="busy" @click="emit('cancelSchedule')">Cancel schedule</button>
        <button v-if="saved" type="button" @click="emit('versions')">Versions</button>
        <button v-if="saved" type="button" :disabled="busy" @click="emit('delete')">Delete article</button>
      </div>
      <p v-if="schedule && schedule.state !== 'cancelled'">{{ schedule.state === 'blocked' ? 'Schedule blocked' : schedule.state === 'admitted' ? 'Publication queued' : 'Scheduled' }}: {{ new Date(schedule.dueAt).toLocaleString() }}</p>
      <div class="modal-actions"><button type="button" @click="emit('close')">Cancel</button><button class="primary" type="submit" :disabled="busy">Done</button></div>
    </form>
  </ManagedEditorDialog>
</template>
<style scoped>.settings-links { display: flex; flex-wrap: wrap; gap: 8px; margin-top: 22px; }</style>