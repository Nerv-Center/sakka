<script setup lang="ts">
// Write-only secret editor row. The component never receives (and so can
// never render) the actual secret value — only `isSet`, the boolean signal
// the backend exposes via `secrets_set`. This is the point: secrets are
// PUT/DELETE actions, not form state that round-trips through a value prop.
import { ref, computed } from 'vue'
import { useI18n } from 'vue-i18n'
import FormField from './FormField.vue'
import Badge from './Badge.vue'

const props = withDefaults(defineProps<{
  label: string
  isSet: boolean
  hint?: string
  placeholder?: string
  loading?: boolean
  inline?: boolean
  ariaDescribedby?: string
  ariaInvalid?: 'true' | 'false' | 'grammar' | 'spelling'
  ariaBusy?: 'true' | 'false'
}>(), {
  loading: false,
})

const emit = defineEmits<{
  set: [value: string]
  clear: []
}>()

const { t } = useI18n()

const value = ref('')
// Explicit "show the input to enter a replacement" toggle for the
// already-configured case — distinct from the always-shown input in the
// unset case.
const rotating = ref(false)

// Unset always shows the input; configured shows it only once Rotate was
// clicked. Either way it's the same input/button pair — only the label and
// surrounding row differ.
const showInput = computed(() => !props.isSet || rotating.value)

function commit() {
  if (!value.value || props.loading) return
  emit('set', value.value)
  // Never hold onto a typed value longer than needed, and collapse the
  // rotate panel immediately rather than waiting on the parent to flip
  // `isSet` back after the API round-trip.
  value.value = ''
  rotating.value = false
}

function startRotate() {
  rotating.value = true
}
</script>

<template>
  <FormField :label="label" :hint="inline ? undefined : hint" :hide-label="inline" v-slot="{ id }">
    <div v-if="showInput" class="flex items-center gap-2" :class="{ 'mt-1': !inline }">
      <input
        :id="id"
        :aria-label="label"
        :aria-describedby="ariaDescribedby"
        :aria-invalid="ariaInvalid"
        :aria-busy="ariaBusy"
        v-model="value"
        type="password"
        class="input-base secret-input__field flex-1"
        data-testid="secret-input"
        :placeholder="placeholder ?? t('ui.secretInput.placeholder')"
        :disabled="loading"
        autocomplete="off"
        @keydown.enter="commit"
      >
      <button
        class="btn-primary secret-input__btn text-xs shrink-0"
        data-testid="secret-set"
        :aria-label="`${label} — ${isSet ? t('ui.secretInput.save') : t('ui.secretInput.set')}`"
        :disabled="!value || loading"
        @click="commit"
      >
        {{ isSet ? t('ui.secretInput.save') : t('ui.secretInput.set') }}
      </button>
    </div>
    <div v-else class="flex items-center gap-2" :class="{ 'mt-1': !inline }">
      <Badge v-if="!inline" variant="emerald" size="xs">{{ t('ui.secretInput.configured') }}</Badge>
      <span class="text-admin-muted tracking-widest text-xs select-none">••••••••</span>
      <div class="flex-1"></div>
      <button
        class="btn-secondary text-xs shrink-0"
        data-testid="secret-rotate"
        :aria-label="`${label} — ${t('ui.secretInput.rotate')}`"
        :disabled="loading"
        @click="startRotate"
      >
        {{ t('ui.secretInput.rotate') }}
      </button>
      <button
        class="btn-danger text-xs shrink-0"
        data-testid="secret-clear"
        :aria-label="`${label} — ${t('ui.secretInput.clear')}`"
        :disabled="loading"
        @click="emit('clear')"
      >
        {{ t('ui.secretInput.clear') }}
      </button>
    </div>
  </FormField>
</template>

<style scoped>
/* Phones: the field and the Set/Save button are at least 44 px high. */
@media (max-width: 700px) {
  .secret-input__field { min-height: 44px; }
  .secret-input__btn { min-height: 44px; padding: 0 16px; font-size: 14px; }
}
</style>
