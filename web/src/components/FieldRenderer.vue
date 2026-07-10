<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import { optionLabel } from '@/utils/optionLabels'
import SectionStyleGallery from './SectionStyleGallery.vue'
import HeroStyleGallery from './HeroStyleGallery.vue'
import HeroDecoratorGallery from './HeroDecoratorGallery.vue'
import CardStyleGallery from './CardStyleGallery.vue'
import PresetPicker from './ui/PresetPicker.vue'
import ToggleSwitch from './ui/ToggleSwitch.vue'
import NumberStepper from './ui/NumberStepper.vue'
import { blogLayoutPresets } from './ui/wireframes'

interface FieldDef {
  name: string
  label: string
  field_type: string
  default?: unknown
  options?: string[]
}

const props = defineProps<{ field: FieldDef; value: unknown; theme: string }>()
const emit = defineEmits<{ (e: 'update', v: string | number | boolean): void }>()

const { t } = useI18n()

const str = (fallback = '') =>
  typeof props.value === 'string' ? props.value : ((props.field.default as string) ?? fallback)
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
  <CardStyleGallery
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
    @update:model-value="emit('update', $event)"
  />
  <input
    v-else-if="field.field_type === 'image' || field.field_type === 'text'"
    type="text"
    class="field-input"
    :value="str()"
    :placeholder="field.field_type === 'image' ? 'media/…' : ''"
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
