<script setup lang="ts">
/**
 * @deprecated Use RangeSlider directly with `references` prop instead.
 * This wrapper exists for backward compatibility with LayoutPage.
 */
import { computed, inject, type Ref } from 'vue'
import { useI18n } from 'vue-i18n'
import RangeSlider from './RangeSlider.vue'
import type { ReferencePoint } from './RangeSlider.vue'

const { t } = useI18n()

const COMMON_SCREENS = computed<ReferencePoint[]>(() => [
  { label: t('ui.cssUnitInput.mobile'), value: 375 },
  { label: t('ui.cssUnitInput.tablet'), value: 768 },
  { label: '1080p', value: 1920 },
  { label: '1440p', value: 2560 },
])

const props = withDefaults(defineProps<{
  modelValue: number
  unit: string
  label: string
  min: number
  max: number
  step?: number
  previewWidth?: number
  rootFontSize?: number
}>(), {
  step: 1,
  previewWidth: 0,
  rootFontSize: 16,
})

const emit = defineEmits<{
  'update:modelValue': [value: number]
}>()

const injectedPreviewWidth = inject<Ref<number>>('uiEditorPreviewWidth', null as any)

const toPx = computed(() => {
  if (props.unit === 'rem') return (v: number) => v * props.rootFontSize
  if (props.unit === 'px') return (v: number) => v
  return undefined
})
</script>

<template>
  <RangeSlider
    :model-value="modelValue"
    :min="min"
    :max="max"
    :step="step"
    :label="label"
    :unit="unit"
    :references="toPx ? COMMON_SCREENS : []"
    :to-px="toPx ?? undefined"
    @update:model-value="emit('update:modelValue', $event)"
  />
</template>
