<script setup lang="ts">
import { computed, ref, useId } from 'vue'
import MediaPickerModal from '@/components/MediaPickerModal.vue'
import MediaImage from '@/components/ui/MediaImage.vue'
import { usePageEditorI18n } from '@/composables/usePageEditorI18n'
import SlideDetails from './SlideDetails.vue'
import RichTextField from './RichTextField.vue'
import { Value } from '@sinclair/typebox/value'
import { LinkDestination } from '@/api/generated'
import DestinationField from '@/components/navigation/DestinationField.vue'
import type { TextLinks } from './rich-text-links'
import { useDestinationOwner } from '@/components/navigation/destination-context'
import { useLibraryAltLookup, type LibraryDetails } from '@/composables/useLibraryAlt'

type Kind = 'layers' | 'slides' | 'buttons' | 'images'
type Item = Record<string, unknown>
const props = defineProps<{ kind: Kind; items: Item[]; links?: TextLinks; uploadSpace?: string }>()
const emit = defineEmits<{ update: [items: Item[], links?: TextLinks] }>()
const { t } = usePageEditorI18n()
const destinationOwner = useDestinationOwner()
function destination(item: Item): LinkDestination | null {
  const value = { target: item.target, ...(item.section_id ? { section_id: item.section_id } : {}) }
  return Value.Check(LinkDestination, value) ? value : null
}
function updateDestination(index: number, value: LinkDestination | null) {
  emit('update', props.items.map((item, i) => i === index ? { ...item, url: '', target: value?.target ?? null, section_id: value?.section_id ?? null } : item))
}
const picking = ref<{ index: number; field: string } | null>(null)
const fields = computed(() => ({
  layers: ['src', 'mobile_src', 'alt', 'placement'],
  slides: ['title', 'heading_image', 'image', 'mobile_image', 'alt', 'thumbnail', 'body', 'url', 'label'],
  buttons: ['label', 'url', 'image'],
  images: ['src', 'alt', 'caption', 'url'],
}[props.kind]))
const mediaFields = ['src', 'image', 'heading_image', 'mobile_src', 'mobile_image', 'thumbnail']
const fieldLabels = { src: 'image', image: 'image', heading_image: 'headingImage', mobile_src: 'mobileImage', mobile_image: 'mobileImage', thumbnail: 'thumbnail', alt: 'alt', placement: 'placement', title: 'heading', body: 'description', url: 'buttonUrl', label: 'label', caption: 'caption' } as const
const string = (value: unknown) => typeof value === 'string' ? value : ''
const details = (item: Item) => (item.details ?? []) as { label: string; value: string }[]
const label = (field: string) => t(fieldLabels[field as keyof typeof fieldLabels])
// The page leaves out a button with no link, so a labelled button without one
// would vanish from the page without a word.
const missingLink = (item: Item) => props.kind === 'buttons' && string(item.label).trim() !== '' && string(item.url).trim() === '' && !item.target
const linkError = (item: Item) => missingLink(item) ? t('buttonLinkMissing') : undefined
const linkErrorId = useId()
function update(index: number, field: string, value: unknown) { emit('update', props.items.map((item, i) => i === index ? { ...item, [field]: value } : item)) }
function add() {
  const item: Item = Object.fromEntries(fields.value.map(field => [field, field === 'placement' ? 'foreground' : '']))
  item.id = `${props.kind}-${crypto.randomUUID()}`
  if (props.kind === 'slides') item.details = []
  emit('update', [...props.items, item])
}
function move(index: number, offset: number) {
  const items = [...props.items]
  items.splice(index + offset, 0, items.splice(index, 1)[0]!)
  emit('update', items)
}
// The image an item's alt text describes; choosing it copies the library's alt text, and a gallery image's caption too.
const mainImage = computed(() => ({ layers: 'src', slides: 'image', images: 'src', buttons: undefined }[props.kind]))
const libraryAlt = useLibraryAltLookup()
const altId = useId()
function choose(url: string, details?: LibraryDetails | null) {
  const target = picking.value
  picking.value = null
  if (!target) return
  const copied: Item = {}
  if (details && target.field === mainImage.value) {
    const item = props.items[target.index]
    // A decorative image keeps its empty alt text.
    if (!item?.alt_decorative) copied.alt = details.alt
    if (props.kind === 'images') copied.caption = details.caption
  }
  emit('update', props.items.map((item, i) => i === target.index ? { ...item, [target.field]: url.replace(/^\/?media\//, ''), ...copied } : item))
}
/** Checking clears the alt text and marks the image decorative; unchecking leaves the field empty and drops the mark. */
function setDecorative(index: number, decorative: boolean) {
  emit('update', props.items.map((item, i) => {
    if (i !== index) return item
    if (decorative) return { ...item, alt: '', alt_decorative: true }
    const rest = { ...item }
    delete rest.alt_decorative
    return rest
  }))
}
</script>

<template>
  <div class="collection"><h3>{{ t(kind) }}</h3>
    <div v-for="(item, index) in items" :key="string(item.id) || index" class="collection-item">
      <div class="row-actions">
        <strong>{{ item.title || item.label || item.alt || `${t(kind)} ${index + 1}` }}</strong>
        <button type="button" :disabled="index === 0" :aria-label="t('moveUp')" @click="move(index, -1)"><span class="i-carbon-chevron-up" aria-hidden="true" /></button>
        <button type="button" :disabled="index === items.length - 1" :aria-label="t('moveDown')" @click="move(index, 1)"><span class="i-carbon-chevron-down" aria-hidden="true" /></button>
        <button type="button" :aria-label="t('remove')" @click="emit('update', items.filter((_, i) => i !== index))"><span class="i-carbon-trash-can" aria-hidden="true" /></button>
      </div>
      <template v-for="field in fields" :key="field">
        <div v-if="mediaFields.includes(field)" class="field">
          <span>{{ label(field) }}</span>
          <div class="media-field"><MediaImage v-if="item[field]" :src="string(item[field])" alt="" />
            <button type="button" @click="picking = { index, field }">{{ t('chooseImage') }}</button>
            <button v-if="item[field]" type="button" @click="update(index, field, '')">{{ t('removeImage') }}</button>
          </div>
        </div>
        <RichTextField v-else-if="field === 'body'" :model-value="string(item[field])" :label="label(field)" :links="links" @apply="(body, links) => emit('update', items.map((entry, i) => i === index ? { ...entry, body } : entry), links)" @update:model-value="update(index, field, $event)" />
        <div v-else-if="field === 'alt'" class="field alt-field">
          <div class="field-top">
            <label :for="`${altId}-${index}`">{{ label(field) }}</label>
            <label class="check"><input type="checkbox" :checked="item.alt_decorative === true" @change="setDecorative(index, ($event.target as HTMLInputElement).checked)">{{ t('decorativeImage') }}</label>
          </div>
          <input :id="`${altId}-${index}`" type="text" :value="item.alt_decorative === true ? '' : item.alt" :disabled="item.alt_decorative === true"
            :placeholder="item.alt_decorative === true ? undefined : libraryAlt(string(mainImage ? item[mainImage] : '')) || undefined" @input="update(index, field, ($event.target as HTMLInputElement).value)">
        </div>
        <DestinationField v-else-if="field === 'url' && destinationOwner" :model-value="destination(item)" :legacy-url="string(item.url)" removable :error="linkError(item)" @update:model-value="updateDestination(index, $event)" @update:legacy-url="update(index, 'url', $event)" />
        <label v-else class="field"><span>{{ label(field) }}</span>
          <select v-if="field === 'placement'" :value="item[field]" @change="update(index, field, ($event.target as HTMLSelectElement).value)">
            <option v-for="placement in ['background','foreground','left','right','logo']" :key="placement" :value="placement">{{ t(placement as 'background') }}</option>
          </select>
          <input v-else :value="item[field]" :aria-invalid="field === 'url' && linkError(item) ? 'true' : undefined"
            :aria-describedby="field === 'url' && linkError(item) ? `${linkErrorId}-${index}` : undefined" @input="update(index, field, ($event.target as HTMLInputElement).value)">
        </label>
        <p v-if="field === 'url' && !destinationOwner && linkError(item)" :id="`${linkErrorId}-${index}`" role="alert" class="field-error">{{ linkError(item) }}</p>
      </template>
      <SlideDetails v-if="kind === 'slides'" :details="details(item)" @update="update(index, 'details', $event)" />
    </div>
    <button type="button" :disabled="items.length >= (kind === 'layers' ? 16 : 32)" @click="add">{{ t('addItem') }}</button>
  </div>
  <MediaPickerModal v-if="picking" :upload-space="uploadSpace" @select="choose" @close="picking = null" />
</template>

<style scoped>
.collection-item { border: 1px solid var(--admin-border); border-radius: 6px; padding: 12px; margin-bottom: 12px; }
.field { display: flex; flex-direction: column; gap: 6px; margin-bottom: 12px; font-size: 12px; }
.field input, .field textarea, .field select { width: 100%; min-width: 0; padding: 8px; border: 1px solid var(--admin-border); border-radius: 5px; background: var(--admin-bg); color: var(--admin-fg); font: inherit; font-size: 14px; }
.field textarea { resize: vertical; }
.field-top { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
.check { display: inline-flex; align-items: center; gap: 6px; color: var(--admin-muted); cursor: pointer; }
.field .check input { width: auto; padding: 0; accent-color: var(--admin-accent); }
.field input:disabled { opacity: .55; }
.field-error { margin: -6px 0 12px; font-size: 12px; color: var(--admin-danger-text); }
.row-actions, .media-field { display: flex; gap: 6px; align-items: center; flex-wrap: wrap; margin-bottom: 10px; }
.row-actions strong { flex: 1; min-width: 0; overflow-wrap: anywhere; font-size: 12px; }
.media-field img { width: 64px; height: 64px; object-fit: contain; background: var(--admin-bg); }
button { display: inline-flex; align-items: center; justify-content: center; min-height: 36px; min-width: 36px; padding: 6px 9px; background: var(--admin-surface); color: var(--admin-fg); border: 1px solid var(--admin-border); border-radius: 5px; cursor: pointer; }
button:disabled { opacity: .45; cursor: default; }
:is(button,input,textarea,select):focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
/* 44px touch targets. The checkbox is tapped through its label, which centres it beside its text. */
@container page-editor (max-width:800px) { button { min-width: 44px; min-height: 44px; } .field input:not([type="checkbox"]), .field select, .check { min-height: 44px; } .field input, .field textarea, .field select { font-size: 16px; } }
</style>
