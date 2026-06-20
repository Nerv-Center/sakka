<script setup lang="ts">
/**
 * Renders one registry control as a string-valued field. Every setting in the
 * registry is modeled as a string at the storage boundary (the KV store and the
 * nullable space columns are text), so this component takes/emits a string and
 * adapts each control kind. The toggle maps 'true'/'false' strings.
 */
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { SettingDescriptor } from './settings-registry'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import LicensePicker from '@/components/ui/LicensePicker.vue'

const props = defineProps<{
  descriptor: SettingDescriptor
  modelValue: string
  /** For control === 'theme-picker': the available theme slugs. */
  themes?: string[]
}>()

const emit = defineEmits<{ 'update:modelValue': [value: string] }>()

const { t } = useI18n()

const boolValue = computed(() => props.modelValue === 'true')

const themeOptions = computed(() => [
  { name: t('kanri.settings.settingControl.default'), slug: '' },
  ...(props.themes ?? []).filter(t => t.toLowerCase() !== 'vanilla-base').map(t => ({ name: t, slug: t })),
])
</script>

<template>
  <!-- text -->
  <input
    v-if="descriptor.control === 'text'"
    type="text"
    class="input-base"
    :value="modelValue"
    @input="emit('update:modelValue', ($event.target as HTMLInputElement).value)"
  >

  <!-- select (native, so the vitest option assertion is stable) -->
  <select
    v-else-if="descriptor.control === 'select'"
    class="input-base"
    :value="modelValue"
    @change="emit('update:modelValue', ($event.target as HTMLSelectElement).value)"
  >
    <option v-for="o in descriptor.options ?? []" :key="o.slug" :value="o.slug">{{ o.name }}</option>
  </select>

  <!-- toggle -->
  <ToggleSwitch
    v-else-if="descriptor.control === 'toggle'"
    :model-value="boolValue"
    @update:model-value="emit('update:modelValue', $event ? 'true' : 'false')"
  />

  <!-- theme-picker -->
  <SearchSelect
    v-else-if="descriptor.control === 'theme-picker'"
    :model-value="modelValue"
    :options="themeOptions"
    :placeholder="t('kanri.settings.settingControl.default')"
    @update:model-value="emit('update:modelValue', $event as string)"
  />

  <!-- license -->
  <LicensePicker
    v-else-if="descriptor.control === 'license'"
    :model-value="modelValue"
    size="small"
    :placeholder="t('kanri.settings.settingControl.default')"
    @update:model-value="emit('update:modelValue', $event)"
  />
</template>
