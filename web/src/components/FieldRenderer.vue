<script setup lang="ts">
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { optionLabel } from '@/utils/optionLabels'
import SectionStyleGallery from './SectionStyleGallery.vue'
import HeroStyleGallery from './HeroStyleGallery.vue'
import HeroDecoratorGallery from './HeroDecoratorGallery.vue'
import CardStylePicker from './CardStylePicker.vue'
import MediaPickerModal from './MediaPickerModal.vue'
import MediaImage from './ui/MediaImage.vue'
import PresetPicker from './ui/PresetPicker.vue'
import ToggleSwitch from './ui/ToggleSwitch.vue'
import NumberStepper from './ui/NumberStepper.vue'
import SegmentedControl from './ui/SegmentedControl.vue'
import { blogLayoutPresets } from './ui/wireframes'

interface FieldDef {
  name: string
  label: string
  field_type: string
  default?: unknown
  options?: string[]
  /** Render hint: "segmented" shows a select's options as a segmented control. */
  control?: string
}

const props = defineProps<{ field: FieldDef; value: unknown; theme: string }>()
const emit = defineEmits<{ (e: 'update', v: string | number | boolean): void }>()

const { t } = useI18n()

const str = (fallback = '') =>
  typeof props.value === 'string' ? props.value : ((props.field.default as string) ?? fallback)

// Image fields pick from the media library instead of taking a raw path.
const showMediaPicker = ref(false)
function onMediaSelect(url: string) {
  // Store the media-relative path: consumers (the hero template) render
  // src="/media/{value}", so keeping the /media/ prefix would double it.
  emit('update', url.replace(/^\/?media\//, ''))
  showMediaPicker.value = false
}
</script>

<template>
  <SectionStyleGallery
    v-if="field.field_type === 'section_style'"
    :model-value="str('grid')"
    :theme="theme"
    @update:model-value="emit('update', $event)"
  />
  <HeroStyleGallery
    v-else-if="field.field_type === 'hero_style'"
    :model-value="str('focus')"
    :theme="theme"
    @update:model-value="emit('update', $event)"
  />
  <HeroDecoratorGallery
    v-else-if="field.field_type === 'hero_decorator'"
    :model-value="str('')"
    :theme="theme"
    @update:model-value="emit('update', $event)"
  />
  <CardStylePicker
    v-else-if="field.field_type === 'card_style'"
    :model-value="str('')"
    :theme="theme"
    @update:model-value="emit('update', $event)"
  />
  <PresetPicker
    v-else-if="field.field_type === 'preset'"
    :model-value="str('cards')"
    :presets="blogLayoutPresets"
    @update:model-value="emit('update', $event)"
  />
  <SegmentedControl
    v-else-if="field.field_type === 'select' && field.control === 'segmented'"
    :model-value="str()"
    :options="(field.options || []).map(o => ({ value: o, label: optionLabel(o) }))"
    :aria-label="field.label"
    @update:model-value="emit('update', $event)"
  />
  <select
    v-else-if="field.field_type === 'select'"
    class="field-input"
    :value="str()"
    @change="emit('update', ($event.target as HTMLSelectElement).value)"
  >
    <option v-for="opt in field.options || []" :key="opt" :value="opt">{{ optionLabel(opt) }}</option>
  </select>
  <textarea
    v-else-if="field.field_type === 'textarea'"
    rows="3"
    :value="str()"
    @input="emit('update', ($event.target as HTMLTextAreaElement).value)"
  ></textarea>
  <textarea
    v-else-if="field.field_type === 'slugs'"
    rows="3"
    :placeholder="t('components.fieldRenderer.slugsPlaceholder')"
    :value="typeof value === 'string' ? value : (Array.isArray(value) ? (value as string[]).join('\n') : '')"
    @input="emit('update', ($event.target as HTMLTextAreaElement).value)"
  ></textarea>
  <ToggleSwitch
    v-else-if="field.field_type === 'boolean'"
    :model-value="!!value"
    :aria-label="field.label"
    @update:model-value="emit('update', $event)"
  />
  <span v-else-if="field.field_type === 'image'" class="image-field">
    <span class="image-thumb" data-testid="image-field-thumb">
      <MediaImage v-if="str()" :src="str()" alt="" />
      <span v-else class="image-none">{{ t('components.fieldRenderer.noImage') }}</span>
    </span>
    <button type="button" class="image-browse" data-testid="image-field-browse" @click="showMediaPicker = true">
      {{ t('components.fieldRenderer.browseMedia') }}
    </button>
    <button
      v-if="str()"
      type="button"
      class="image-clear"
      data-testid="image-field-clear"
      :title="t('components.fieldRenderer.removeImage')"
      :aria-label="t('components.fieldRenderer.removeImage')"
      @click="emit('update', '')"
    >
      <span class="i-carbon-close"></span>
    </button>
    <MediaPickerModal v-if="showMediaPicker" @select="onMediaSelect" @close="showMediaPicker = false" />
  </span>
  <input
    v-else-if="field.field_type === 'text'"
    type="text"
    class="field-input"
    :value="str()"
    @change="emit('update', ($event.target as HTMLInputElement).value)"
  >
  <NumberStepper
    v-else
    :model-value="typeof value === 'number' ? value : null"
    :min="0"
    :placeholder="typeof field.default === 'number' ? field.default : undefined"
    @update:model-value="emit('update', $event === null ? '' : $event)"
  />
</template>

<style scoped>
.image-field { display: flex; align-items: center; gap: 0.5rem; }
.image-thumb {
  width: 2.6rem; height: 2.6rem; border-radius: 6px; overflow: hidden; flex: none;
  border: 1px dashed var(--admin-border); background: var(--admin-bg);
  display: flex; align-items: center; justify-content: center;
}
.image-thumb img { width: 100%; height: 100%; object-fit: cover; }
.image-thumb:has(img) { border-style: solid; }
.image-none { font-size: 0.58rem; color: var(--admin-muted); }
.image-browse {
  background: var(--admin-bg); border: 1px solid var(--admin-border); border-radius: 6px;
  color: var(--admin-fg); font-size: 0.72rem; font-weight: 600; padding: 0.35rem 0.6rem;
  cursor: pointer; font-family: inherit; transition: border-color 0.12s;
}
.image-browse:hover { border-color: var(--admin-accent); }
.image-clear {
  width: 1.5rem; height: 1.5rem; display: flex; align-items: center; justify-content: center;
  background: none; border: 0; border-radius: 5px; color: var(--admin-muted);
  cursor: pointer; font-size: 0.7rem; transition: background 0.12s, color 0.12s;
}
.image-clear:hover { background: var(--admin-accent-soft); color: var(--admin-fg); }
</style>
