<script setup lang="ts">
import { computed, ref } from 'vue'
import type { PageSection } from '@/api/page-editor'
import { usePageEditorI18n } from '@/composables/usePageEditorI18n'
import SectionFieldRow from '@/kanri/panels/SectionFieldRow.vue'
import MediaPickerModal from '@/components/MediaPickerModal.vue'
const props = defineProps<{ modelValue: PageSection['band']; theme: string }>()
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
</script>
<template>
  <details class="band"><summary>{{ t('band') }}</summary>
    <SectionFieldRow v-for="field in fields" :key="field.name" :field="field" :value="modelValue[field.name]" :theme="theme" @update="update(field.name, $event)" />
    <label v-if="modelValue.sticky"><span>{{ t('scrollDistance') }}</span><input :value="modelValue.sticky_height" placeholder="200vh" @change="update('sticky_height', ($event.target as HTMLInputElement).value)"></label>
    <label><span>{{ t('backgroundColor') }}</span><input :value="modelValue.background_color" @change="update('background_color', ($event.target as HTMLInputElement).value)"></label>
    <div class="background-image"><span>{{ t('backgroundImage') }}</span><div>
      <img v-if="modelValue.background_image" :src="modelValue.background_image.startsWith('/') ? modelValue.background_image : `/media/${modelValue.background_image}`" alt="">
      <button type="button" @click="picking = true">{{ t('chooseImage') }}</button>
      <button v-if="modelValue.background_image" type="button" @click="update('background_image', '')">{{ t('removeImage') }}</button>
    </div></div>
    <MediaPickerModal v-if="picking" @close="picking = false" @select="update('background_image', $event.replace(/^\/?media\//, '')); picking = false" />
  </details>
</template>
<style scoped>
.band { margin-top: 18px; font-size: 12px; }.band summary { padding: 10px 0; cursor: pointer; }
.band > :deep(.field) { margin: 10px 0; }
label, .background-image { display: flex; flex-direction: column; gap: 6px; margin: 12px 0; }
input { width: 100%; min-width: 0; font: inherit; padding: 9px 10px; border: 1px solid var(--admin-border); border-radius: 5px; background: var(--admin-bg); color: var(--admin-fg); }
.background-image > div { display: flex; flex-wrap: wrap; gap: 6px; }img { width: 44px; height: 44px; object-fit: cover; }
button { min-height: 36px; padding: 6px 9px; border: 1px solid var(--admin-border); border-radius: 5px; background: var(--admin-surface); color: var(--admin-fg); cursor: pointer; }
:is(input,button,summary):focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
@container page-editor (max-width:800px) { .band > :deep(.field) { min-height: 44px; } button { min-height: 44px; }input { font-size: 16px; } }
</style>
