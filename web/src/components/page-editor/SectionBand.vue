<script setup lang="ts">
import { computed, ref, useId, watch } from 'vue'
import type { PageSection } from '@/api/page-editor'
import { usePageEditorI18n } from '@/composables/usePageEditorI18n'
import SectionFieldRow from '@/kanri/panels/SectionFieldRow.vue'
import MediaPickerModal from '@/components/MediaPickerModal.vue'
import MediaImage from '@/components/ui/MediaImage.vue'
import ColorSeedInput from '@/components/ui/ColorSeedInput.vue'
const props = defineProps<{ modelValue: PageSection['band']; theme: string; uploadSpace?: string }>()
const emit = defineEmits<{ 'update:modelValue': [PageSection['band']] }>()
const { t } = usePageEditorI18n()
const picking = ref(false)
const fields = computed(() => [
  { name: 'full_bleed' as const, label: t('fullWidthBand'), field_type: 'boolean' },
  { name: 'sticky' as const, label: t('pinWhileScrolling'), field_type: 'boolean' },
])
function update(name: keyof PageSection['band'], value: string | number | boolean) {
  emit('update:modelValue', { ...props.modelValue, [name]: value })
}
// The forms the page document accepts: none, a color name, or #rgb, #rgba,
// #rrggbb or #rrggbbaa. Anything else stays in the field with an error and
// never reaches the section, so the save and the preview do not fail on it.
const COLOR = /^([a-z]+|#([0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8}))?$/i
const colorErrorId = useId()
const colorDraft = ref(props.modelValue.background_color)
const colorInvalid = ref(false)
watch(() => props.modelValue.background_color, value => { colorDraft.value = value; colorInvalid.value = false })
function commitColor(value: string) {
  colorDraft.value = value
  colorInvalid.value = !COLOR.test(value)
  if (!colorInvalid.value && value !== props.modelValue.background_color) update('background_color', value)
}
</script>
<template>
  <details class="band"><summary>{{ t('band') }}</summary>
    <SectionFieldRow v-for="field in fields" :key="field.name" :field="field" :value="modelValue[field.name]" :theme="theme" @update="update(field.name, $event)" />
    <label v-if="modelValue.sticky"><span>{{ t('scrollDistance') }}</span><input :value="modelValue.sticky_height" placeholder="200vh" @change="update('sticky_height', ($event.target as HTMLInputElement).value)"></label>
    <div class="color-field"><span>{{ t('backgroundColor') }}</span>
      <ColorSeedInput :model-value="colorDraft" emit-invalid clearable :maxlength="32" :label="t('backgroundColor')" :aria-invalid="colorInvalid ? 'true' : undefined" :aria-describedby="colorInvalid ? colorErrorId : undefined"
        @update:model-value="colorDraft = $event" @change="commitColor" />
      <p v-if="colorInvalid" :id="colorErrorId" role="alert" class="field-error">{{ t('invalidColor') }}</p>
    </div>
    <div class="background-image"><span>{{ t('backgroundImage') }}</span><div>
      <MediaImage v-if="modelValue.background_image" :src="modelValue.background_image" alt="" />
      <button type="button" @click="picking = true">{{ t('chooseImage') }}</button>
      <button v-if="modelValue.background_image" type="button" @click="update('background_image', '')">{{ t('removeImage') }}</button>
    </div></div>
    <MediaPickerModal v-if="picking" :upload-space="uploadSpace" @close="picking = false" @select="update('background_image', $event.replace(/^\/?media\//, '')); picking = false" />
  </details>
</template>
<style scoped>
.band { margin-top: 18px; font-size: 12px; }.band summary { padding: 10px 0; cursor: pointer; }
.band > :deep(.field) { margin: 10px 0; }
label, .background-image, .color-field { display: flex; flex-direction: column; gap: 6px; margin: 12px 0; }
input { width: 100%; min-width: 0; font: inherit; padding: 9px 10px; border: 1px solid var(--admin-border); border-radius: 5px; background: var(--admin-bg); color: var(--admin-fg); }
.background-image > div { display: flex; flex-wrap: wrap; gap: 6px; }.field-error { margin: 0; color: var(--admin-danger, #b91c1c); }img { width: 44px; height: 44px; object-fit: cover; }
button { min-height: 36px; padding: 6px 9px; border: 1px solid var(--admin-border); border-radius: 5px; background: var(--admin-surface); color: var(--admin-fg); cursor: pointer; }
:is(input,button,summary):focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
@container page-editor (max-width:800px) {
  .band > :deep(.field), button, .color-field :deep(.swatch) { min-height: 44px; }
  .color-field :deep(.swatch) { min-width: 44px; }
  input, .color-field :deep(.hex-input) { min-height: 44px; font-size: 16px; }
}
</style>
