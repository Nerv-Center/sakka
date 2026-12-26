<script setup lang="ts">
import { computed, ref } from 'vue'
import type { PageSection } from '@/api/page-editor'
import type { SectionTypeDef, PageEditorCatalog, LinkDestination } from '@/api/generated'
import type { SpaceInfo, SpaceSection, PostEntry } from '@/api/types'
import { usePageEditorI18n } from '@/composables/usePageEditorI18n'
import SectionFieldRow from '@/kanri/panels/SectionFieldRow.vue'
import PostsSectionBody from '@/kanri/panels/PostsSectionBody.vue'
import MediaPickerModal from '@/components/MediaPickerModal.vue'
import MediaImage from '@/components/ui/MediaImage.vue'
import SectionCollection from './SectionCollection.vue'
import TabSections from './TabSections.vue'
import ChildSections from './ChildSections.vue'
import RichTextField from './RichTextField.vue'
import HeroBackground from './HeroBackground.vue'
import SectionBand from './SectionBand.vue'
import DestinationField from '@/components/navigation/DestinationField.vue'
import { useDestinationOwner } from '@/components/navigation/destination-context'

const props = defineProps<{ section: PageSection; definition?: SectionTypeDef; theme: string; posts: PostEntry[]; spaces: Pick<SpaceInfo, 'slug' | 'name'>[]; defaultSpace?: string; types?: SectionTypeDef[]; depth?: number; sectionCount?: number; categories?: PageEditorCatalog['categories']; bylines?: PageEditorCatalog['bylines'] }>()
const emit = defineEmits<{ update: [values: Record<string, unknown>]; select: [id: string] }>()
const { t } = usePageEditorI18n()
const destinationOwner = useDestinationOwner()
function heroDestination(value: LinkDestination | null) {
  emit('update', { cta_url: '', cta_target: value?.target ?? null, cta_section_id: value?.section_id ?? null })
}
const picking = ref<string | number | null>(null)
const sectionValue = (name: string): unknown => (props.section as unknown as Record<string, unknown>)[name]
type FieldDef = SectionTypeDef['fields'][number]
const isOptionalNumber = (field: FieldDef) => field.field_type === 'number' && field.optional === true
function inputValue(field: FieldDef) {
  if (isOptionalNumber(field) && field.name in props.section) return sectionValue(field.name) ?? ''
  return sectionValue(field.name) ?? field.default ?? ''
}
function inputUpdate(field: FieldDef, value: string) {
  if (field.field_type !== 'number') return value
  return isOptionalNumber(field) && value === '' ? null : Number(value)
}
const fields = computed(() => props.definition?.fields.filter(f =>
  f.field_type !== 'hidden' && !['images', 'items', 'layers', 'buttons', 'slides', 'tabs', 'sections', 'style', 'reveal', 'background_video', 'video_poster', 'video_autoplay', 'video_loop'].includes(f.name) && (!f.show_when || sectionValue(f.show_when.field) === f.show_when.eq)) ?? [])
const appearanceFields = computed(() => props.definition?.fields.filter(f => ['style', 'reveal'].includes(f.name) && !(props.section.type === 'group' && f.name === 'style')) ?? [])
const groupStyle = computed(() => props.section.type === 'group' ? props.definition?.fields.find(f => f.name === 'style') : undefined)
const portalSection = computed<SpaceSection>(() => {
  if (props.section.type !== 'posts') return { ...props.section }
  const presentation = props.section.presentation
  return { ...props.section, layout: presentation.kind === 'section' ? presentation.style : presentation.layout }
})
const missingCategory = computed(() => props.section.type === 'posts' && props.section.category && !categoryChoices.value.some(c => c.slug === (props.section.type === 'posts' ? props.section.category : null)))
const effectiveSpace = computed(() => (props.section.type === 'posts' ? props.section.space : null) || props.defaultSpace)
const categoryChoices = computed(() => {
  const space = effectiveSpace.value
  const groups = new Map<string, Set<string>>()
  for (const category of props.categories ?? []) {
    if (space && category.space !== space) continue
    const names = groups.get(category.slug) ?? new Set<string>(); names.add(category.name); groups.set(category.slug, names)
  }
  return [...groups].map(([slug, names]) => ({ slug, name: [...names].join(' / ') }))
})
const tagChoices = computed(() => [...new Set(props.posts.filter(p => props.section.type !== 'posts' || ((!effectiveSpace.value || p.space === effectiveSpace.value) && (!props.section.category || p.category === props.section.category))).flatMap(p => p.tags))].sort())
const bylineChoices = computed(() => [...new Set((props.bylines ?? []).filter(choice => !effectiveSpace.value || choice.space === effectiveSpace.value).map(choice => choice.name))].sort())
const layoutField = computed(() => {
  if (props.section.type !== 'posts') return undefined
  return { name: 'layout', label: t('layout'), field_type: props.section.presentation.kind === 'section' ? 'section_style' : 'preset' }
})
const sharedTypes = ['section_style', 'hero_style', 'hero_decorator', 'card_style', 'preset', 'boolean']
function stringValue(value: unknown) { return typeof value === 'string' ? value : '' }
function updatePosts(value: SpaceSection) {
  // The Portal control deletes unset rule fields; this editor emits patches,
  // so express their reset explicitly rather than preserving the old value.
  if (props.section.type !== 'posts') return
  const { layout, ...values } = value
  const presentation = typeof layout === 'string' ? props.section.presentation.kind === 'section'
    ? { kind: 'section', style: layout } : { kind: 'cards', layout } : props.section.presentation
  emit('update', { ...values, presentation, space: value.space ?? null,
    count: value.count ?? (props.section.allocation === 'remaining' && !props.section.pagination ? null : 6) })
}
function updatePagination(value: string | number | boolean) {
  if (props.section.type === 'posts') emit('update', { pagination: Boolean(value), count: value && !props.section.count ? 6 : props.section.count })
}
function selectImage(url: string) {
  if (typeof picking.value === 'string') emit('update', { [picking.value]: url.replace(/^\/?media\//, '') })
  picking.value = null
}
</script>

<template>
  <template v-if="section.type === 'posts'"><PostsSectionBody :model-value="portalSection" :posts="posts" :spaces="spaces" :theme="theme"
    :layout-field="layoutField" :default-space="defaultSpace" :allow-all="section.allocation === 'remaining' && !section.pagination" @update:model-value="updatePosts">
      <template #recent-filters>
        <label class="editor-field"><span>{{ t('category') }}</span><select :value="section.category ?? ''" @change="emit('update', { category: ($event.target as HTMLSelectElement).value || null })"><option value="">{{ t('allCategories') }}</option><option v-if="missingCategory" :value="section.category">{{ section.category }}</option><option v-for="category in categoryChoices" :key="category.slug" :value="category.slug">{{ category.name }}</option></select></label>
        <label class="editor-field"><span>{{ t('tag') }}</span><select :value="section.tag ?? ''" @change="emit('update', { tag: ($event.target as HTMLSelectElement).value || null })"><option value="">{{ t('allTags') }}</option><option v-if="section.tag && !tagChoices.includes(section.tag)" :value="section.tag">{{ section.tag }}</option><option v-for="tag in tagChoices" :key="tag" :value="tag">{{ tag }}</option></select></label>
        <label class="editor-field"><span>{{ t('byline') }}</span><select :value="section.byline ?? ''" @change="emit('update', { byline: ($event.target as HTMLSelectElement).value || null })"><option value="">{{ t('allBylines') }}</option><option v-if="section.byline && !bylineChoices.includes(section.byline)" :value="section.byline">{{ section.byline }}</option><option v-for="byline in bylineChoices" :key="byline" :value="byline">{{ byline }}</option></select></label>
      </template>
    </PostsSectionBody>
    <SectionFieldRow class="shared-field" v-for="field in definition?.fields.filter(f => f.name === 'pagination')" :key="field.name"
      :field="{ ...field, control: field.control ?? undefined, hint: field.hint ?? undefined }" :value="section.pagination" :theme="theme" @update="updatePagination" />
  </template>
  <template v-else>
    <template v-for="field in fields" :key="field.name">
      <HeroBackground v-if="section.type === 'hero' && field.name === 'hero_image'" :section="section" :upload-space="defaultSpace" @update="emit('update', $event)" />
      <DestinationField v-else-if="destinationOwner && section.type === 'hero' && field.name === 'cta_url'" :model-value="section.cta_target ? { target: section.cta_target, section_id: section.cta_section_id ?? undefined } : null" :legacy-url="section.cta_url" removable :error="section.cta_text.trim() && !section.cta_url.trim() && !section.cta_target ? t('buttonLinkMissing') : undefined" @update:model-value="heroDestination" @update:legacy-url="emit('update', { cta_url: $event })" />
      <SectionFieldRow class="shared-field" v-else-if="sharedTypes.includes(field.field_type)" :field="{ ...field, control: field.control ?? undefined, hint: field.hint ?? undefined }"
        :value="sectionValue(field.name)" :theme="theme" @update="emit('update', { [field.name]: $event })" />
      <PostsSectionBody v-else-if="section.type === 'featured_posts' && field.name === 'slugs'" selection-only :model-value="{ type: 'posts', source: 'featured', slugs: section.slugs }" :posts="posts" :spaces="spaces" :theme="theme" @update:model-value="emit('update', { slugs: $event.slugs })" />
      <RichTextField v-else-if="field.name === 'body' && ['text', 'buttons'].includes(section.type)" :model-value="stringValue(sectionValue(field.name))" :links="section.links ?? {}" @apply="(body, links) => emit('update', { [field.name]: body, links })" @update:model-value="emit('update', { [field.name]: $event })" />
      <div v-else-if="field.field_type === 'image'" class="editor-field">
        <span>{{ field.label }}</span>
        <div class="media-field">
          <MediaImage v-if="sectionValue(field.name)" :src="stringValue(sectionValue(field.name))" alt="" />
          <button type="button" @click="picking = field.name">{{ t('chooseImage') }}</button>
          <button v-if="sectionValue(field.name)" type="button" @click="emit('update', { [field.name]: '' })">{{ t('removeImage') }}</button>
        </div>
      </div>
      <label v-else class="editor-field">
        <span>{{ field.label }}</span>
        <textarea v-if="field.field_type === 'slugs'" :value="Array.isArray(sectionValue(field.name)) ? (sectionValue(field.name) as string[]).join('\n') : ''" rows="4"
          @input="emit('update', { [field.name]: ($event.target as HTMLTextAreaElement).value.split('\n').map(s => s.trim()).filter(Boolean) })" />
        <textarea v-else-if="field.field_type === 'textarea'" :value="stringValue(sectionValue(field.name))" rows="4"
          @input="emit('update', { [field.name]: ($event.target as HTMLTextAreaElement).value })" />
        <select v-else-if="field.field_type === 'select' || field.field_type === 'hero_style'" :value="sectionValue(field.name)"
          @change="emit('update', { [field.name]: ($event.target as HTMLSelectElement).value })">
          <option v-for="option in field.options ?? []" :key="option" :value="option">{{ option }}</option>
        </select>
        <input v-else :type="field.field_type === 'number' ? 'number' : 'text'" :value="inputValue(field)" :placeholder="isOptionalNumber(field) ? t('all') : undefined"
          @input="emit('update', { [field.name]: inputUpdate(field, ($event.target as HTMLInputElement).value) })">
      </label>
    </template>
    <SectionCollection v-if="section.type === 'hero'" kind="layers" :items="section.layers" :links="section.links ?? {}" :upload-space="defaultSpace" @update="(items, links) => emit('update', { layers: items, ...(links ? { links } : {}) })" />
    <SectionCollection v-if="section.type === 'hero'" kind="buttons" :items="section.buttons" :links="section.links ?? {}" :upload-space="defaultSpace" @update="(items, links) => emit('update', { buttons: items, ...(links ? { links } : {}) })" />
    <SectionCollection v-if="section.type === 'carousel'" kind="slides" :items="section.slides" :links="section.links ?? {}" :upload-space="defaultSpace" @update="(items, links) => emit('update', { slides: items, ...(links ? { links } : {}) })" />
    <SectionCollection v-if="section.type === 'gallery'" kind="images" :items="section.images" :links="section.links ?? {}" :upload-space="defaultSpace" @update="(items, links) => emit('update', { images: items, ...(links ? { links } : {}) })" />
    <SectionCollection v-if="section.type === 'buttons'" kind="buttons" :items="section.items" :links="section.links ?? {}" :upload-space="defaultSpace" @update="(items, links) => emit('update', { items: items, ...(links ? { links } : {}) })" />
    <TabSections v-if="section.type === 'tabs'" :tabs="section.tabs" :types="types ?? []" :depth="depth ?? 0" :section-count="sectionCount ?? 0" @update="emit('update', { tabs: $event })" @select="emit('select', $event)" />
    <template v-if="section.type === 'group'">
      <label v-if="groupStyle" class="editor-field"><span>{{ groupStyle.label }}</span><select :value="section.style" @change="emit('update', { style: ($event.target as HTMLSelectElement).value })"><option v-for="option in groupStyle.options" :key="option" :value="option">{{ option || t('themeDefault') }}</option></select></label>
      <h3 class="group-heading">{{ t('sections') }}</h3>
      <ChildSections :sections="section.sections" :types="types ?? []" :depth="depth ?? 0" :section-count="sectionCount ?? 0" @update="emit('update', { sections: $event })" @select="emit('select', $event)" />
    </template>
  </template>
  <details v-if="appearanceFields.length" class="appearance-fields"><summary>{{ t('appearance') }}</summary>
    <template v-for="field in appearanceFields" :key="field.name">
      <label class="editor-field"><span>{{ field.label }}</span><select :value="sectionValue(field.name)" @change="emit('update', { [field.name]: ($event.target as HTMLSelectElement).value })"><option v-for="option in field.options" :key="option" :value="option">{{ option || t('themeDefault') }}</option></select></label>
    </template>
  </details>
  <SectionBand :model-value="section.band" :theme="theme" :upload-space="defaultSpace" @update:model-value="emit('update', { band: $event })" />
  <MediaPickerModal v-if="picking !== null" :upload-space="defaultSpace" @select="selectImage" @close="picking = null" />
</template>

<style scoped>
.editor-field { display: flex; flex-direction: column; gap: 6px; margin-bottom: 15px; font-size: 12px; }
.shared-field { margin-bottom: 12px; }
.group-heading { margin: 18px 0 10px; font-size: 13px; }
.editor-field input, .editor-field select, .editor-field textarea { width: 100%; min-width: 0; padding: 9px 10px; border: 1px solid var(--admin-border); border-radius: 5px; background: var(--admin-bg); color: var(--admin-fg); font: inherit; font-size: 14px; }
.editor-field textarea { resize: vertical; }
button { min-height: 36px; border: 1px solid var(--admin-border); background: var(--admin-surface); color: var(--admin-fg); border-radius: 5px; padding: 6px 9px; cursor: pointer; }
.media-field, .row-actions { display: flex; gap: 6px; flex-wrap: wrap; }
.media-field img { height: 44px; width: 44px; object-fit: cover; }
.row-actions { margin-bottom: 10px; }
.appearance-fields { margin-top: 18px; }.appearance-fields summary { cursor: pointer; padding: 10px 0; font-size: 12px; }
:is(button,input,select,textarea):focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
:deep(.field-label) { font-size: 12px; }
@container page-editor (max-width: 800px) { button { min-height: 44px; } .editor-field input, .editor-field textarea, .editor-field select { min-height: 44px; font-size: 16px; } :deep(button:not([role="switch"])) { min-width: 44px; min-height: 44px; } .shared-field { min-height: 44px; } :deep(button[role="switch"])::before { content: ""; position: absolute; inset: -12px -4px; } :deep(.slot) { min-height: 44px; font-size: 16px; } }
</style>
