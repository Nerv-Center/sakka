<script setup lang="ts">
import { computed, useId } from 'vue'
import { useI18n } from 'vue-i18n'
import DateInput from './DateInput.vue'
import messages from '@/i18n/locales/publication-date.en.json'
import { isPublicationDateValid, publicationDateParts, publicationDateValue } from '@/utils/publication-date'

const props = defineProps<{ modelValue: string; disabled?: boolean }>()
const emit = defineEmits<{ 'update:modelValue': [value: string] }>()
const { t } = useI18n<{ message: typeof messages }, 'en'>({ useScope: 'local', messages: { en: messages } })
const id = useId()
const invalid = computed(() => !isPublicationDateValid(props.modelValue))
const parts = computed(() => publicationDateParts(props.modelValue))
const timezone = Intl.DateTimeFormat().resolvedOptions().timeZone

function update(date: string, time: string) {
  const value = publicationDateValue(date, time)
  emit('update:modelValue', value ?? (time ? `${date}T${time}` : date))
}
</script>

<template>
  <div class="publication-date">
    <div class="publication-date-fields">
      <div>
        <label :for="`${id}-date`">{{ t('date') }}</label>
        <DateInput :id="`${id}-date`" :model-value="parts.date" required :disabled="disabled"
          :aria-describedby="`${id}-timezone`" :aria-invalid="invalid || undefined"
          @update:model-value="update($event, parts.time)" />
      </div>
      <div>
        <label :for="`${id}-time`">{{ t('time') }}</label>
        <input :id="`${id}-time`" type="time" step="1" :value="parts.time" :disabled="disabled"
          :aria-describedby="`${id}-timezone`" :aria-invalid="invalid || undefined"
          class="text-sm px-2.5 py-1.5 rounded-md border border-admin-border bg-admin-surface text-admin-fg outline-none focus:border-admin-accent"
          @input="update(parts.date, ($event.target as HTMLInputElement).value)">
      </div>
    </div>
    <p :id="`${id}-timezone`" class="timezone">{{ timezone }}</p>
    <p v-if="invalid" role="alert" class="date-error">{{ t('invalid') }}</p>
  </div>
</template>

<style scoped>
.publication-date-fields { display: grid; grid-template-columns: minmax(0, 1.2fr) minmax(0, 1fr); gap: 12px; }
.publication-date-fields > div { min-width: 0; }
label { display: block; color: var(--admin-muted); font-size: 12px; margin-bottom: 6px; }
input { width: 100%; min-width: 0; min-height: 38px; }
input:disabled { background: var(--admin-bg); color: var(--admin-muted); }
.timezone { color: var(--admin-muted); font-size: 12px; margin: 6px 0 0; }
.date-error { color: var(--admin-danger-text); font-size: 12px; margin: 6px 0 0; }
@media (max-width: 660px) { input { min-height: 44px; font-size: 16px; } }
</style>
