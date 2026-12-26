<script setup lang="ts">
import { computed, nextTick, onMounted, ref, toRef, useId, watch } from 'vue'
import type { PostStatus } from '../../api/generated'
import type { PostEditableMetadata } from '../../editor/visual/document-types'
import type { EditorMediaOperations, MediaItem } from '../../editor/visual/editor-host'
import type { PostSchedule } from '../../editor/visual/save-flight'
import { usePostPageI18n } from '../../composables/usePostPageI18n'
import { useScheduleBlockedLabel } from '../../composables/useScheduleBlockedLabel'
import { useSpaceNotesCache } from '../../composables/useSpaceNotesCache'
import type { AddressInput } from '../../composables/visual-post/address'
import { formatDateTime } from '../../utils/time-format'
import ManagedEditorDialog from './ManagedEditorDialog.vue'
import InsertImageDialog from './InsertImageDialog.vue'
import ParentPicker from './ParentPicker.vue'
import LicensePicker from '../ui/LicensePicker.vue'
import ToggleSwitch from '../ui/ToggleSwitch.vue'
/**
 * `addressInUse`: the address last applied is taken; shown under the Address field until the author edits the address.
 * `versionCounts`: null while the counts load or when they could not be loaded. `defaultLicense`: the name of the licence a post without one gets.
 */
const props = defineProps<{ metadata: PostEditableMetadata; slug: string; category: string; categories: { slug: string; name: string }[]; schedule?: PostSchedule | null; saved: boolean; busy?: boolean
  addressInUse?: boolean; status: PostStatus | null; versionCounts: { published: number; drafts: number } | null; media: EditorMediaOperations; defaultLicense: string; space: string }>()
const emit = defineEmits<{ close: []; apply: [value: { location: AddressInput; metadata: Partial<PostEditableMetadata> }]; addressEdited: []; schedule: []; cancelSchedule: []; versions: []; unpublish: []; delete: [] }>()
const i18n = usePostPageI18n()
const { t, dateLocale } = i18n
const scheduleBlockedLabel = useScheduleBlockedLabel(i18n)
const addressErrorId = useId(), coverId = useId(), licenceId = useId(), parentId = useId(), scheduleId = useId(), versionsId = useId()
const slug = ref(props.slug), category = ref(props.category), tags = ref(props.metadata.tags.join(', ')), visibility = ref(props.metadata.visibility), byline = ref(props.metadata.byline), date = ref(props.metadata.date)
/** The old editor stored covers as `/media/<name>`; the library and the engine use `<name>`. */
const cover = ref(props.metadata.cover?.replace(/^\/media\//, '') ?? null), sticky = ref(props.metadata.sticky), parent = ref({ category: props.metadata.parentCategory, slug: props.metadata.parentSlug })
/** The picker's empty option is the site default, which the post stores as no licence. */
const licence = ref(props.metadata.license ?? '')
const choosingCover = ref(false), choosingParent = ref(false)

const coverName = computed(() => cover.value ? cover.value.slice(cover.value.lastIndexOf('/') + 1) : '')
const coverUrl = ref<string>()
let coverRequest = 0
watch(cover, async name => {
  const request = ++coverRequest
  coverUrl.value = undefined
  if (!name) return
  // A file the library cannot find shows by name only.
  let url: string | undefined
  try { url = await props.media.resolve(name) } catch { url = undefined }
  if (request === coverRequest) coverUrl.value = url
}, { immediate: true })
const coverChange = ref<HTMLButtonElement>(), coverChoose = ref<HTMLButtonElement>()
/** Sets or removes the cover, then focuses the button that replaces the one used. */
async function setCover(name: string | null) {
  cover.value = name; choosingCover.value = false
  await nextTick()
  ;(name ? coverChange : coverChoose).value?.focus()
}
function chooseCover(item: MediaItem) { void setCover(item.name) }

const notes = useSpaceNotesCache(toRef(props, 'space'))
onMounted(() => { void notes.refresh() })
/** The parent's title once the space's posts have loaded; its slug until then. A parent written without its category is in this post's category. */
const parentTitle = computed(() => {
  const { category: parentCategory, slug: parentSlug } = parent.value
  if (!parentSlug) return ''
  const inCategory = parentCategory ?? category.value
  return notes.notes.value.find(note => note.category_slug === inCategory && note.slug === parentSlug)?.title ?? parentSlug
})
const parentChange = ref<HTMLButtonElement>()
/** Closes the post list and returns focus to the row's Change button. */
async function closeParentList() { choosingParent.value = false; await nextTick(); parentChange.value?.focus() }
function chooseParent(value: { category: string | null; slug: string | null }) { parent.value = value; void closeParentList() }

const scheduled = computed(() => props.schedule && props.schedule.state !== 'cancelled' ? props.schedule : null)
/** A post opened from its file has no schedule here, only a status. */
const blocked = computed(() => scheduled.value ? scheduled.value.state === 'blocked' : props.status?.state === 'scheduleBlocked')
/** A schedule that will not publish on its own says so; a waiting one shows its time only. */
const scheduleText = computed(() => {
  const value = scheduled.value
  if (blocked.value) return scheduleBlockedLabel(value?.dueAt ?? props.status?.scheduledFor)
  if (!value) return t('settings.notScheduled')
  const dueAt = formatDateTime(value.dueAt, dateLocale.value)
  return value.state === 'waiting' ? dueAt : t('settings.scheduleLine', { state: t('settings.scheduleQueued'), dueAt })
})
const versionText = computed(() => props.versionCounts
  ? t('settings.versionCounts', { published: props.versionCounts.published, drafts: t('settings.drafts', { n: props.versionCounts.drafts }, props.versionCounts.drafts) }) : '')

function apply() {
  emit('apply', { location: { category: category.value, slug: slug.value }, metadata: { tags: tags.value.split(',').map(value => value.trim()).filter(Boolean), visibility: visibility.value, byline: byline.value, date: date.value,
    cover: cover.value, license: licence.value || null, sticky: sticky.value, parentCategory: parent.value.category, parentSlug: parent.value.slug } })
}
</script>
<template>
  <ManagedEditorDialog :title="t('settings.title')" :close-label="t('dialog.close', { title: t('settings.title').toLowerCase() })" @close="emit('close')">
    <form class="article-settings" @submit.prevent="apply">
      <label><span class="field-name">{{ t('settings.address') }}</span><span class="address-field"><span class="address-prefix">/{{ category }}/</span><input v-model="slug" :required="saved"
        :aria-invalid="addressInUse || undefined" :aria-describedby="addressInUse ? addressErrorId : undefined" @input="emit('addressEdited')"></span></label>
      <p v-if="addressInUse" :id="addressErrorId" class="field-error address-error">{{ t('settings.addressInUse') }}</p>
      <label v-if="categories.length > 1"><span class="field-name">{{ t('settings.category') }}</span><select v-model="category" @change="emit('addressEdited')"><option v-for="item in categories" :key="item.slug" :value="item.slug">{{ item.name }}</option></select></label>
      <label><span class="field-name">{{ t('settings.tags') }}</span><input v-model="tags"></label>
      <label><span class="field-name">{{ t('settings.byline') }}</span><input v-model="byline"></label>
      <label><span class="field-name">{{ t('settings.date') }}</span><input v-model="date" type="date"></label>
      <label><span class="field-name">{{ t('settings.visibility') }}</span><select v-model="visibility"><option value="public">{{ t('settings.public') }}</option><option value="unlisted">{{ t('settings.unlisted') }}</option><option value="private">{{ t('settings.private') }}</option></select></label>

      <div class="setting cover" role="group" :aria-labelledby="coverId">
        <span :id="coverId" class="field-name">{{ t('settings.cover') }}</span>
        <template v-if="cover">
          <div v-if="coverUrl" class="cover-thumb"><img :src="coverUrl" alt=""></div>
          <div class="cover-meta">
            <span class="cover-name" :title="cover">{{ coverName }}</span>
            <button ref="coverChange" type="button" class="small" @click="choosingCover = true">{{ t('settings.change') }}</button>
            <button type="button" class="small danger-text" @click="setCover(null)">{{ t('settings.remove') }}</button>
          </div>
        </template>
        <div v-else class="cover-empty">
          <span class="i-carbon-image" aria-hidden="true"></span>{{ t('settings.noCover') }}
          <button ref="coverChoose" type="button" class="small" @click="choosingCover = true">{{ t('settings.chooseImage') }}</button>
        </div>
      </div>

      <div class="setting">
        <span :id="licenceId" class="field-name">{{ t('settings.licence') }}</span>
        <LicensePicker v-model="licence" class="licence" :aria-labelledby="licenceId" :clearable="false" full-width :placeholder="t('settings.siteDefault', { name: defaultLicense })" />
      </div>

      <div class="toggle-row">
        <span class="field-name" aria-hidden="true">{{ t('settings.pinned') }}</span>
        <ToggleSwitch v-model="sticky" :aria-label="t('settings.pinned')" />
      </div>

      <div class="setting" role="group" :aria-labelledby="parentId">
        <span :id="parentId" class="field-name">{{ t('settings.parent') }}</span>
        <div class="parent-row">
          <span v-if="parentTitle" class="parent-name">{{ parentTitle }}</span>
          <span v-else class="parent-none">{{ t('settings.noParent') }}</span>
          <button ref="parentChange" type="button" class="small" :aria-expanded="choosingParent" @click="choosingParent = !choosingParent">{{ t('settings.change') }}</button>
        </div>
        <ParentPicker v-if="choosingParent" class="parent-picker-panel" :space-slug="space" :current-slug="slug" :current-category="category"
          :parent-category="parent.category" :parent-slug="parent.slug" list-only :search-label="t('settings.searchPosts')" :empty-label="t('settings.noMatchingPosts')"
          :none-label="t('settings.noParent')" @update:parent="chooseParent" @close="closeParentList" />
      </div>

      <div class="setting" role="group" :aria-labelledby="scheduleId">
        <span :id="scheduleId" class="field-name">{{ t('settings.schedule') }}</span>
        <div class="action-row">
          <span class="row-value" :class="{ muted: !scheduled && !blocked }">{{ scheduleText }}</span>
          <button type="button" class="small" :disabled="busy" @click="emit('schedule')"><span class="i-carbon-calendar" aria-hidden="true"></span>{{ scheduled || blocked ? t('settings.change') : t('settings.schedule') }}</button>
          <button v-if="scheduled?.state === 'waiting' || scheduled?.state === 'blocked'" type="button" class="small" :disabled="busy" @click="emit('cancelSchedule')"><span class="i-carbon-close" aria-hidden="true"></span>{{ t('settings.cancel') }}</button>
        </div>
      </div>

      <div v-if="saved" class="setting" role="group" :aria-labelledby="versionsId">
        <span :id="versionsId" class="field-name">{{ t('settings.versions') }}</span>
        <div class="action-row">
          <span class="row-value">{{ versionText }}</span>
          <button type="button" class="small" @click="emit('versions')"><span class="i-carbon-recently-viewed" aria-hidden="true"></span>{{ t('settings.open') }}</button>
        </div>
      </div>

      <div v-if="saved" class="post-actions">
        <button v-if="status?.state === 'published'" type="button" class="warn" :disabled="busy" @click="emit('unpublish')"><span class="i-carbon-view-off" aria-hidden="true"></span>{{ t('settings.unpublish') }}</button>
        <button type="button" class="danger" :disabled="busy" @click="emit('delete')"><span class="i-carbon-trash-can" aria-hidden="true"></span>{{ t('settings.delete') }}</button>
      </div>
      <div class="modal-actions"><button type="button" @click="emit('close')">{{ t('settings.cancel') }}</button><button class="primary" type="submit" :disabled="busy">{{ t('settings.done') }}</button></div>
    </form>
  </ManagedEditorDialog>
  <InsertImageDialog v-if="choosingCover" :media="media" :used-names="cover ? [cover] : []" :title="t('settings.cover')" :confirm-label="t('settings.chooseImage')" @insert="chooseCover" @close="choosingCover = false" />
</template>
<style scoped>
.article-settings label, .article-settings .setting, .article-settings .toggle-row { margin-top: 14px; }
.field-name { display: block; font-size: 12px; font-weight: 500; }
.setting > .field-name { margin-bottom: 6px; }
.address-field { display: flex; align-items: center; margin-top: 6px; border: 1px solid var(--admin-control-border); border-radius: 4px; background: var(--admin-bg); font-weight: 400; }
.address-field:focus-within { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
.address-prefix { flex: none; max-width: 50%; overflow: hidden; padding-left: 11px; color: var(--admin-muted); text-overflow: ellipsis; white-space: nowrap; }
.managed-dialog .address-field input { flex: 1; min-width: 0; margin: 0; padding-left: 1px; border: 0; background: transparent; }
.managed-dialog .address-field input:focus-visible { outline: none; }
.address-error { margin: 6px 0 0; }
.managed-dialog button.small { display: inline-flex; align-items: center; gap: 6px; min-height: 32px; padding: 4px 11px; font-size: 12px; }
button span[class^='i-'] { display: inline-block; flex: none; width: 14px; height: 14px; }
.danger-text { color: var(--admin-danger-text); }
.cover-thumb { height: 128px; overflow: hidden; border: 1px solid var(--admin-border); border-radius: 6px; background: var(--admin-bg); }
.cover-thumb img { display: block; width: 100%; height: 100%; object-fit: cover; }
.cover-meta { display: flex; align-items: center; gap: 8px; margin-top: 8px; }
.cover-name { flex: 1; min-width: 0; overflow: hidden; color: var(--admin-muted); font-size: 12px; text-overflow: ellipsis; white-space: nowrap; }
.cover-empty { display: flex; flex-direction: column; align-items: center; gap: 4px; padding: 16px; border: 1px dashed var(--admin-border); border-radius: 6px; background: var(--admin-bg); color: var(--admin-muted); font-size: 12px; }
.cover-empty > span[class^='i-'] { width: 24px; height: 24px; }
.cover-empty button { margin-top: 6px; }
.licence :deep(.select-trigger) { width: 100%; min-height: 40px; font-size: 13px; }
/* The dialog's field rule would put the search text under the picker's search icon. */
.managed-dialog .licence :deep(input[role='combobox']) { margin-top: 0; padding-left: 28px; }
.toggle-row { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
/* A 44 px tall touch target around the 20 px switch. */
.toggle-row :deep(.toggle-switch)::after { content: ''; position: absolute; inset: -12px -4px; }
.parent-row { display: flex; align-items: center; gap: 10px; }
.parent-name, .parent-none { flex: 1; min-width: 0; overflow: hidden; padding: 9px 11px; border: 1px solid var(--admin-control-border); border-radius: 4px; text-overflow: ellipsis; white-space: nowrap; }
.parent-none { border-style: dashed; color: var(--admin-muted); }
.parent-picker-panel { margin-top: 8px; }
.action-row { display: flex; align-items: center; gap: 10px; min-height: 40px; }
.row-value { flex: 1; min-width: 0; }
.row-value.muted { color: var(--admin-muted); }
.post-actions { display: flex; flex-wrap: wrap; gap: 8px; margin-top: 24px; padding-top: 18px; border-top: 1px solid var(--admin-border); }
.post-actions button { display: inline-flex; align-items: center; gap: 8px; }
.post-actions button span[class^='i-'] { width: 15px; height: 15px; }
.managed-dialog .post-actions .warn { border-color: var(--admin-warning); }
.post-actions .warn span[class^='i-'] { color: var(--admin-warning-text); }
.managed-dialog .post-actions .danger { border-color: var(--admin-danger); background: var(--admin-danger); color: #fff; }
@media (max-width: 700px) {
  .managed-dialog button.small, .licence :deep(.select-trigger) { min-height: 44px; }
  .toggle-row { min-height: 44px; }
}
</style>
