<script setup lang="ts">
import { computed, ref } from 'vue'
import type { PageSection } from '@/api/page-editor'
import type { SectionTypeDef } from '@/api/generated'
import type { SpaceInfo, SpaceSection, PostEntry } from '@/api/types'
import { usePageEditorI18n } from '@/composables/usePageEditorI18n'
import SectionFieldRow from '@/kanri/panels/SectionFieldRow.vue'
import PostsSectionBody from '@/kanri/panels/PostsSectionBody.vue'
import MediaPickerModal from '@/components/MediaPickerModal.vue'

const props = defineProps<{ section: PageSection; definition?: SectionTypeDef; theme: string; posts: PostEntry[]; spaces: SpaceInfo[] }>()
const emit = defineEmits<{ update: [values: Record<string, unknown>] }>()
const { t } = usePageEditorI18n()
const picking = ref<string | number | null>(null)
const sectionValue = (name: string): unknown => (props.section as unknown as Record<string, unknown>)[name]
const fields = computed(() => props.definition?.fields.filter(f =>
  !['images', 'items'].includes(f.name) && (!f.show_when || sectionValue(f.show_when.field) === f.show_when.eq)) ?? [])
const images = computed(() => props.section.type === 'gallery' ? props.section.images ?? [] : [])
const items = computed(() => props.section.type === 'buttons' ? props.section.items ?? [] : [])
const portalSection = computed<SpaceSection>(() => ({ ...props.section }))
const layoutField = computed(() => {
  const field = props.definition?.fields.find(f => f.name === 'layout')
  return field ? { ...field, control: field.control ?? undefined, hint: field.hint ?? undefined } : undefined
})
const sharedTypes = ['section_style', 'hero_decorator', 'card_style', 'preset', 'boolean']
function stringValue(value: unknown) { return typeof value === 'string' ? value : '' }
function updatePosts(value: SpaceSection) {
  // The Portal control deletes unset rule fields; this editor emits patches,
  // so express their reset explicitly rather than preserving the old value.
  emit('update', { ...value, space: value.space ?? null, count: value.count ?? 6 })
}
function updateImage(index: number, key: string, value: string) { emit('update', { images: images.value.map((image, i) => i === index ? { ...image, [key]: value } : image) }) }
function updateItem(index: number, key: string, value: string) { emit('update', { items: items.value.map((item, i) => i === index ? { ...item, [key]: value } : item) }) }
function selectImage(url: string) {
  const src = url.replace(/^\/?media\//, '')
  if (typeof picking.value === 'number') updateImage(picking.value, 'src', src)
  else if (picking.value === 'new') emit('update', { images: [...images.value, { src, alt: '', caption: '' }] })
  else if (picking.value) emit('update', { [picking.value]: src })
  picking.value = null
}
</script>

<template>
  <PostsSectionBody v-if="section.type === 'posts'" :model-value="portalSection" :posts="posts" :spaces="spaces" :theme="theme"
    :layout-field="layoutField" @update:model-value="updatePosts" />
  <template v-else>
    <template v-for="field in fields" :key="field.name">
      <SectionFieldRow v-if="sharedTypes.includes(field.field_type)" :field="{ ...field, control: field.control ?? undefined, hint: field.hint ?? undefined }"
        :value="sectionValue(field.name)" :theme="theme" @update="emit('update', { [field.name]: $event })" />
      <div v-else-if="field.field_type === 'image'" class="field">
        <span>{{ field.label }}</span>
        <div class="media-field">
          <img v-if="sectionValue(field.name)" :src="`/media/${stringValue(sectionValue(field.name))}`" alt="">
          <button type="button" @click="picking = field.name">{{ t('chooseImage') }}</button>
          <button v-if="sectionValue(field.name)" type="button" @click="emit('update', { [field.name]: '' })">{{ t('removeImage') }}</button>
        </div>
      </div>
      <label v-else class="field">
        <span>{{ field.label }}</span>
        <textarea v-if="field.field_type === 'textarea' || field.field_type === 'slugs'" :value="stringValue(sectionValue(field.name))" rows="4"
          @input="emit('update', { [field.name]: ($event.target as HTMLTextAreaElement).value })" />
        <select v-else-if="field.field_type === 'select' || field.field_type === 'hero_style'" :value="sectionValue(field.name)"
          @change="emit('update', { [field.name]: ($event.target as HTMLSelectElement).value })">
          <option v-for="option in field.options ?? []" :key="option" :value="option">{{ option }}</option>
        </select>
        <input v-else :type="field.field_type === 'number' ? 'number' : 'text'" :value="sectionValue(field.name) ?? field.default ?? ''"
          @input="emit('update', { [field.name]: field.field_type === 'number' ? Number(($event.target as HTMLInputElement).value) : ($event.target as HTMLInputElement).value })">
      </label>
    </template>
    <div v-if="section.type === 'gallery'" class="collection">
      <h3>{{ t('galleryImages') }}</h3>
      <div v-for="(image, index) in images" :key="index" class="collection-item">
        <img v-if="image.src" :src="`/media/${image.src}`" alt="">
        <div class="row-actions"><button type="button" @click="picking = index">{{ t('chooseImage') }}</button>
          <button type="button" @click="emit('update', { images: images.filter((_, i) => i !== index) })">{{ t('remove') }}</button></div>
        <label class="field"><span>{{ t('alt') }}</span><input :value="image.alt" @input="updateImage(index, 'alt', ($event.target as HTMLInputElement).value)"></label>
        <label class="field"><span>{{ t('caption') }}</span><input :value="image.caption" @input="updateImage(index, 'caption', ($event.target as HTMLInputElement).value)"></label>
      </div>
      <button type="button" :disabled="images.length >= 32" @click="picking = 'new'">{{ t('addImage') }}</button>
    </div>
    <div v-if="section.type === 'buttons'" class="collection">
      <h3>{{ t('buttons') }}</h3>
      <div v-for="(item, index) in items" :key="index" class="collection-item">
        <label class="field"><span>{{ t('label') }}</span><input :value="item.label" @input="updateItem(index, 'label', ($event.target as HTMLInputElement).value)"></label>
        <label class="field"><span>{{ t('buttonUrl') }}</span><input :value="item.url" type="url" @input="updateItem(index, 'url', ($event.target as HTMLInputElement).value)"></label>
        <button type="button" @click="emit('update', { items: items.filter((_, i) => i !== index) })">{{ t('remove') }}</button>
      </div>
      <button type="button" :disabled="items.length >= 32" @click="emit('update', { items: [...items, { label: '', url: '' }] })">{{ t('addButton') }}</button>
    </div>
  </template>
  <MediaPickerModal v-if="picking !== null" @select="selectImage" @close="picking = null" />
</template>

<style scoped>
.field { display: flex; flex-direction: column; gap: 6px; margin-bottom: 15px; font-size: 12px; }
.field input, .field select, .field textarea { width: 100%; min-width: 0; padding: 9px 10px; border: 1px solid var(--admin-border); border-radius: 5px; background: var(--admin-bg); color: var(--admin-fg); font: inherit; font-size: 14px; }
.field textarea { resize: vertical; }
button { min-height: 36px; border: 1px solid var(--admin-border); background: var(--admin-surface); color: var(--admin-fg); border-radius: 5px; padding: 6px 9px; cursor: pointer; }
.collection-item { border: 1px solid var(--admin-border); padding: 10px; border-radius: 5px; margin: 10px 0; }
.collection-item > img { max-height: 110px; max-width: 100%; object-fit: contain; margin-bottom: 8px; }
.media-field, .row-actions { display: flex; gap: 6px; flex-wrap: wrap; }
.media-field img { height: 44px; width: 44px; object-fit: cover; }
.row-actions { margin-bottom: 10px; }
h3 { font-size: 13px; }
:is(button,input,select,textarea):focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
:deep(.field-label) { font-size: 12px; }
@media (max-width: 800px) { button { min-height: 44px; } .field input, .field textarea, .field select { font-size: 16px; } :deep(button) { min-width: 44px; min-height: 44px; } :deep(.slot) { min-height: 44px; font-size: 16px; } }
</style>
