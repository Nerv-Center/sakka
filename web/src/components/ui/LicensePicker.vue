<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { LICENSE_OPTIONS } from '@/data/licenses'
import SearchSelect from '@/components/ui/SearchSelect.vue'

const { t } = useI18n()

const props = withDefaults(defineProps<{
  modelValue: string
  /** "small" = just the dropdown. "medium" = dropdown + description + custom input. */
  size?: 'small' | 'medium'
  /** Label for the empty/default option. */
  placeholder?: string
  disabled?: boolean
  ariaDescribedby?: string
  ariaBusy?: 'true' | 'false'
  ariaInvalid?: 'true' | 'false'
  /** Id of the visible label; the dropdown is announced as that label, then the chosen licence. */
  ariaLabelledby?: string
  /** Offer a button that clears the licence back to the empty option. */
  clearable?: boolean
  /** Stretch the dropdown to the width of its container. */
  fullWidth?: boolean
}>(), {
  size: 'small',
  placeholder: 'None',
  disabled: false,
  clearable: true,
})

const emit = defineEmits<{
  'update:modelValue': [value: string]
}>()

/** A licence outside the presets is listed under its own text, after the empty option, so it shows as chosen. */
const options = computed(() => [
  {
    name: props.placeholder,
    slug: '',
  },
  ...(props.modelValue && !LICENSE_OPTIONS.some(o => o.slug === props.modelValue) ? [{ name: props.modelValue, slug: props.modelValue }] : []),
  ...LICENSE_OPTIONS.filter(o => o.slug !== ''),
])

const description = computed(() => {
  if (!props.modelValue) return ''
  const opt = LICENSE_OPTIONS.find(o => o.slug === props.modelValue)
  return opt?.desc ?? t('ui.licensePicker.customLicense')
})

const isCustom = computed(() => {
  if (!props.modelValue) return false
  return !LICENSE_OPTIONS.some(o => o.slug === props.modelValue)
})

function handleSelect(val: string) {
  emit('update:modelValue', val)
}
</script>

<template>
  <div>
    <SearchSelect
      :model-value="modelValue"
      :options="(options as unknown as Record<string, string | number | boolean | null | undefined>[])"
      secondary-key="desc"
      :placeholder="placeholder"
      :disabled="disabled"
      :aria-describedby="ariaDescribedby"
      :aria-busy="ariaBusy"
      :aria-invalid="ariaInvalid"
      :aria-labelledby="ariaLabelledby"
      :clearable="clearable"
      :full-width="fullWidth"
      @update:model-value="handleSelect($event as string)"
    />

    <template v-if="size === 'medium'">
      <p v-if="description" class="text-xs text-admin-muted mt-1.5 leading-relaxed">
        {{ description }}
      </p>

      <div v-if="isCustom" class="mt-2">
        <label class="text-xs font-medium text-admin-muted mb-1 block">{{ t('ui.licensePicker.customLicenseLabel') }}</label>
        <input
          type="text"
          :value="modelValue"
          :disabled="disabled"
          :placeholder="t('ui.licensePicker.customLicensePlaceholder')"
          class="w-full text-sm px-2.5 py-1.5 rounded-md border border-admin-border bg-admin-surface text-admin-fg outline-none focus:border-admin-accent placeholder:text-admin-muted disabled:bg-admin-bg disabled:text-admin-muted"
          @input="emit('update:modelValue', ($event.target as HTMLInputElement).value)"
        />
      </div>

      <button
        v-if="modelValue && !isCustom"
        class="text-xs text-admin-accent hover:text-admin-accent bg-transparent border-none cursor-pointer p-0 mt-1.5 disabled:opacity-50 disabled:cursor-default"
        :disabled="disabled"
        @click="emit('update:modelValue', 'custom')"
      >
        {{ t('ui.licensePicker.useCustom') }}
      </button>
    </template>
  </div>
</template>
