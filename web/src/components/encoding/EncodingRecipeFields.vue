<script setup lang="ts">
import type { EncodingCatalog, EncodingRecipe } from '@/api/types'
import FormField from '@/components/ui/FormField.vue'
import NumberStepper from '@/components/ui/NumberStepper.vue'
import RangeSlider from '@/components/ui/RangeSlider.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import { cloneRecipe } from '@/encoding/recipe'

const props = defineProps<{
  modelValue: EncodingRecipe
  limits: EncodingCatalog['limits']
  disabled?: boolean
}>()

const emit = defineEmits<{ 'update:modelValue': [EncodingRecipe] }>()

function updateQuality(quality: number) {
  emit('update:modelValue', { ...cloneRecipe(props.modelValue), quality })
}

function updateVideo<K extends keyof NonNullable<EncodingRecipe['video']>>(
  key: K,
  value: NonNullable<EncodingRecipe['video']>[K],
) {
  const draft = cloneRecipe(props.modelValue)
  if (!draft.video) return
  draft.video[key] = value
  emit('update:modelValue', draft)
}

function updateBlender<K extends keyof NonNullable<EncodingRecipe['blender']>>(
  key: K,
  value: NonNullable<EncodingRecipe['blender']>[K],
) {
  const draft = cloneRecipe(props.modelValue)
  if (!draft.blender) return
  draft.blender[key] = value
  emit('update:modelValue', draft)
}

const formatOptions = [
  { name: 'PNG', slug: 'png' },
  { name: 'JPEG', slug: 'jpeg' },
]

const engineOptions = [
  { name: 'Blender default', slug: '' },
  { name: 'Cycles', slug: 'CYCLES' },
  { name: 'EEVEE', slug: 'BLENDER_EEVEE' },
  { name: 'EEVEE Next', slug: 'BLENDER_EEVEE_NEXT' },
  { name: 'Workbench', slug: 'BLENDER_WORKBENCH' },
]
</script>

<template>
  <div class="space-y-4">
    <FormField
      v-if="modelValue.kind === 'avif'"
      label="Quality"
      hint="Higher quality produces larger AVIF files."
      data-testid="encoding-quality"
    >
      <RangeSlider
        aria-label="AVIF quality"
        :model-value="modelValue.quality"
        :min="limits.image_quality_min"
        :max="limits.image_quality_max"
        :step="1"
        unit="%"
        :disabled="disabled"
        @update:model-value="updateQuality"
      />
    </FormField>

    <p v-else-if="modelValue.kind === 'jxl'" class="text-xs text-admin-muted">
      JPEG XL uses the encoder's default options and has no one-off options.
    </p>

    <template v-else-if="modelValue.kind === 'video' && modelValue.video">
      <FormField label="CRF" hint="Lower values preserve more detail and produce larger files." hide-label>
        <RangeSlider
          label="CRF"
          aria-label="Video CRF"
          :model-value="modelValue.video.crf"
          :min="limits.video_crf_min"
          :max="limits.video_crf_max"
          :step="1"
          :disabled="disabled"
          @update:model-value="updateVideo('crf', $event)"
        />
      </FormField>
      <FormField label="Maximum height" hint="0 keeps the source height.">
        <NumberStepper
          aria-label="Maximum video height"
          :model-value="modelValue.video.max_height"
          :min="0"
          :max="limits.video_max_height"
          :step="2"
          :show-reset="false"
          :disabled="disabled"
          @update:model-value="updateVideo('max_height', $event ?? 0)"
        />
      </FormField>
      <div data-testid="encoding-av1" class="flex items-center justify-between gap-4">
        <div>
          <div class="text-sm text-admin-fg">Additional AV1 output</div>
          <p class="text-xs text-admin-muted mt-0.5">Also create an AV1 variant alongside the web-safe MP4.</p>
        </div>
        <ToggleSwitch
          :model-value="modelValue.video.av1"
          :disabled="disabled"
          aria-label="Additional AV1 output"
          @update:model-value="updateVideo('av1', $event)"
        />
      </div>
    </template>

    <template v-else-if="modelValue.kind === 'blender' && modelValue.blender">
      <FormField label="Frame">
        <NumberStepper
          aria-label="Blender frame"
          :model-value="modelValue.blender.frame"
          :min="0"
          :max="limits.blender_max_frame"
          :show-reset="false"
          :disabled="disabled"
          @update:model-value="updateBlender('frame', $event ?? 0)"
        />
      </FormField>
      <FormField label="Output format" data-testid="encoding-format">
        <SearchSelect
          aria-label="Blender output format"
          :model-value="modelValue.blender.format"
          :options="formatOptions"
          :clearable="false"
          :searchable="false"
          :disabled="disabled"
          @update:model-value="updateBlender('format', String($event))"
        />
      </FormField>
      <FormField label="Render engine" hint="Leave blank to use the engine stored in the scene.">
        <SearchSelect
          aria-label="Blender render engine"
          :model-value="modelValue.blender.engine ?? ''"
          :options="engineOptions"
          :clearable="false"
          :searchable="false"
          :disabled="disabled"
          @update:model-value="updateBlender('engine', String($event) || null)"
        />
      </FormField>
    </template>
  </div>
</template>
