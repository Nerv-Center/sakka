<script setup lang="ts">
/**
 * Admin-styled numeric stepper for exact small counts (replaces the native
 * `input[type=number]` spinner in editor field panels).
 *
 * Three-state model, matching how section number fields cascade:
 *  - `modelValue: number` — an explicit override; shown bold, reset appears.
 *  - `modelValue: null` + `placeholder` — inherits the field's default; the
 *    default is shown muted, and stepping from it makes the value concrete.
 *  - `modelValue: null`, no placeholder — nothing set anywhere; shows a dash.
 */
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'

const props = withDefaults(defineProps<{
  modelValue: number | null
  min?: number
  max?: number
  /** The field's default, shown muted while the value is unset (= inherit). */
  placeholder?: number
}>(), {
  min: 0,
  max: 999,
  placeholder: undefined,
})
const emit = defineEmits<{ 'update:modelValue': [number | null] }>()
const { t } = useI18n()

const isSet = computed(() => typeof props.modelValue === 'number')
const effective = computed(() =>
  isSet.value ? (props.modelValue as number) : (props.placeholder ?? props.min),
)
const display = computed(() =>
  isSet.value || props.placeholder !== undefined ? String(effective.value) : '—',
)

function step(delta: number) {
  const next = Math.min(props.max, Math.max(props.min, effective.value + delta))
  emit('update:modelValue', next)
}
function reset() { emit('update:modelValue', null) }
</script>

<template>
  <div class="num-stepper">
    <div class="group">
      <button
        type="button"
        data-testid="stepper-dec"
        :disabled="effective <= min"
        :aria-label="t('ui.numberStepper.decrease')"
        @click="step(-1)"
      >
        <div class="i-carbon-subtract"></div>
      </button>
      <span class="val" :class="{ 'is-placeholder': !isSet }" data-testid="stepper-value">{{ display }}</span>
      <button
        type="button"
        data-testid="stepper-inc"
        :disabled="effective >= max"
        :aria-label="t('ui.numberStepper.increase')"
        @click="step(1)"
      >
        <div class="i-carbon-add"></div>
      </button>
    </div>
    <button
      v-if="isSet"
      type="button"
      class="reset"
      data-testid="stepper-reset"
      :title="t('ui.numberStepper.reset')"
      :aria-label="t('ui.numberStepper.reset')"
      @click="reset"
    >
      <div class="i-carbon-close"></div>
    </button>
  </div>
</template>

<style scoped>
.num-stepper { display: inline-flex; align-items: center; gap: 0.35rem; }
.group {
  display: inline-flex; align-items: stretch; overflow: hidden;
  background: var(--admin-bg); border: 1px solid var(--admin-border); border-radius: 7px;
}
.group button {
  width: 1.9rem; display: flex; align-items: center; justify-content: center;
  background: transparent; border: 0; color: var(--admin-muted); cursor: pointer;
  font-size: 0.72rem; padding: 0.4rem 0; transition: background 0.12s, color 0.12s;
}
.group button:not(:disabled):hover { background: var(--admin-accent-soft); color: var(--admin-accent); }
.group button:disabled { opacity: 0.35; cursor: default; }
.val {
  min-width: 2.6rem; display: flex; align-items: center; justify-content: center;
  font-size: 0.8rem; font-weight: 600; color: var(--admin-fg);
  border-left: 1px solid var(--admin-border); border-right: 1px solid var(--admin-border);
  padding: 0 0.3rem;
}
.val.is-placeholder { color: var(--admin-muted); font-weight: 400; }
.reset {
  width: 1.4rem; height: 1.4rem; display: flex; align-items: center; justify-content: center;
  background: transparent; border: 0; border-radius: 5px; color: var(--admin-muted);
  cursor: pointer; font-size: 0.68rem; transition: background 0.12s, color 0.12s;
}
.reset:hover { background: var(--admin-accent-soft); color: var(--admin-fg); }
</style>
