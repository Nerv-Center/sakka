<script setup lang="ts">
import { ref, useId } from 'vue'
import type { PostEditableMetadata } from '../../editor/visual/document-types'
import type { PostSchedule } from '../../editor/visual/save-flight'
import { usePostPageI18n } from '../../composables/usePostPageI18n'
import type { AddressInput } from '../../composables/visual-post/address'
import ManagedEditorDialog from './ManagedEditorDialog.vue'
/** `addressInUse`: the address last applied is taken; shown under the Address field until the author edits the address. */
const props = defineProps<{ metadata: PostEditableMetadata; slug: string; category: string; categories: { slug: string; name: string }[]; schedule?: PostSchedule | null; saved: boolean; busy?: boolean
  addressInUse?: boolean }>()
const emit = defineEmits<{ close: []; apply: [value: { location: AddressInput; metadata: Partial<PostEditableMetadata> }]; addressEdited: []; schedule: []; cancelSchedule: []; versions: []; delete: [] }>()
const { t } = usePostPageI18n()
const addressErrorId = useId()
const slug = ref(props.slug), category = ref(props.category), tags = ref(props.metadata.tags.join(', ')), visibility = ref(props.metadata.visibility), byline = ref(props.metadata.byline), date = ref(props.metadata.date)
function apply() { emit('apply', { location: { category: category.value, slug: slug.value }, metadata: { tags: tags.value.split(',').map(value => value.trim()).filter(Boolean), visibility: visibility.value, byline: byline.value, date: date.value } }) }
</script>
<template>
  <ManagedEditorDialog :title="t('settings.title')" :close-label="t('dialog.close', { title: t('settings.title').toLowerCase() })" @close="emit('close')">
    <form @submit.prevent="apply">
      <label>{{ t('settings.address') }}<span class="address-field"><span class="address-prefix">/{{ category }}/</span><input v-model="slug" :required="saved"
        :aria-invalid="addressInUse || undefined" :aria-describedby="addressInUse ? addressErrorId : undefined" @input="emit('addressEdited')"></span></label>
      <p v-if="addressInUse" :id="addressErrorId" class="field-error address-error">{{ t('settings.addressInUse') }}</p>
      <label v-if="categories.length > 1">{{ t('settings.category') }}<select v-model="category" @change="emit('addressEdited')"><option v-for="item in categories" :key="item.slug" :value="item.slug">{{ item.name }}</option></select></label>
      <label>{{ t('settings.tags') }}<input v-model="tags"></label>
      <label>{{ t('settings.byline') }}<input v-model="byline"></label>
      <label>{{ t('settings.date') }}<input v-model="date" type="date"></label>
      <label>{{ t('settings.visibility') }}<select v-model="visibility"><option value="public">{{ t('settings.public') }}</option><option value="unlisted">{{ t('settings.unlisted') }}</option><option value="private">{{ t('settings.private') }}</option></select></label>
      <div class="settings-links">
        <button type="button" :disabled="busy" @click="emit('schedule')">{{ schedule && schedule.state !== 'cancelled' ? t('settings.reschedule') : t('settings.schedule') }}</button>
        <button v-if="schedule?.state === 'waiting' || schedule?.state === 'blocked'" type="button" :disabled="busy" @click="emit('cancelSchedule')">{{ t('settings.cancelSchedule') }}</button>
        <button v-if="saved" type="button" @click="emit('versions')">{{ t('settings.versions') }}</button>
        <button v-if="saved" type="button" :disabled="busy" @click="emit('delete')">{{ t('settings.delete') }}</button>
      </div>
      <p v-if="schedule && schedule.state !== 'cancelled'">{{ t('settings.scheduleLine', { state: schedule.state === 'blocked' ? t('settings.scheduleBlocked') : schedule.state === 'admitted' ? t('settings.scheduleQueued') : t('settings.scheduleWaiting'), dueAt: new Date(schedule.dueAt).toLocaleString() }) }}</p>
      <div class="modal-actions"><button type="button" @click="emit('close')">{{ t('settings.cancel') }}</button><button class="primary" type="submit" :disabled="busy">{{ t('settings.done') }}</button></div>
    </form>
  </ManagedEditorDialog>
</template>
<style scoped>
.settings-links { display: flex; flex-wrap: wrap; gap: 8px; margin-top: 22px; }
.address-field { display: flex; align-items: center; margin-top: 6px; border: 1px solid var(--admin-control-border); border-radius: 4px; background: var(--admin-bg); font-weight: 400; }
.address-field:focus-within { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
.address-prefix { flex: none; max-width: 50%; overflow: hidden; padding-left: 11px; color: var(--admin-muted); text-overflow: ellipsis; white-space: nowrap; }
.managed-dialog .address-field input { flex: 1; min-width: 0; margin: 0; padding-left: 1px; border: 0; background: transparent; }
.managed-dialog .address-field input:focus-visible { outline: none; }
.address-error { margin: 6px 0 0; }
</style>