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
 *
 * The displayed value is directly editable (typing, arrow keys), not just
 * via the +/- buttons: input is parsed and clamped to [min, max] as you
 * type and finalized on blur, falling back to the last valid value (or
 * min) instead of ever emitting NaN. With `strict`, typed input is checked
 * on Enter or blur instead of being clamped (see the prop).
 */
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'

const props = withDefaults(defineProps<{
  modelValue: number | null
  min?: number
  max?: number
  /** Amount added or subtracted by the buttons and arrow keys. */
  step?: number
  /** The field's default, shown muted while the value is unset (= inherit). */
  placeholder?: number
  /** Hide the reset-to-inherit (×) button even when a value is set. For
   *  contexts where the value never has a true unset/inherit state (e.g.
   *  a compact popover row for an always-concrete preference) — the
   *  button's "reset to null" semantics don't apply there. */
  showReset?: boolean
  /** Blocks the input and every button (step, reset) natively, plus a
   *  matching guard on every mutating handler — same pattern as
   *  ToggleSwitch's own `disabled` prop, and for the same reason: a
   *  mounted test dispatches events directly on the node, bypassing
   *  native disabled/focus gating, so the native attribute alone isn't
   *  enough. Matters beyond tests too: without the handler-level guard,
   *  a second step/keystroke while a caller's own commit is still in
   *  flight would still mutate this component's local `draft` (the
   *  displayed value) even though the caller's own re-entrancy guard
   *  silently drops the resulting update — the shown value would then
   *  visibly diverge from whatever actually got committed. */
  disabled?: boolean
  ariaLabel?: string
  ariaDescribedby?: string
  ariaBusy?: 'true' | 'false'
  ariaInvalid?: 'true' | 'false'
  /** Check typed input instead of clamping it. Typing emits nothing; Enter
   *  or blur emits the typed number when it lies within [min, max], and
   *  otherwise emits `invalid` with the typed text, which stays in the box
   *  so it can be corrected. Clearing the text restores the current value.
   *  The buttons and arrow keys still step and clamp. While nothing is
   *  being typed, the box follows `modelValue` even when focused, so after
   *  a save it shows the saved value. */
  strict?: boolean
}>(), {
  min: 0,
  max: 999,
  step: 1,
  placeholder: undefined,
  showReset: true,
  disabled: false,
  strict: false,
})
const emit = defineEmits<{ 'update:modelValue': [number | null]; invalid: [text: string] }>()
const { t } = useI18n()

const isSet = computed(() => typeof props.modelValue === 'number')
const effective = computed(() =>
  isSet.value ? (props.modelValue as number) : (props.placeholder ?? props.min),
)
// Plain digits, placeholder included: the text is editable, and a grouped
// "1,000" (or "1.000", which Number() reads as 1) breaks typing into it.
const display = computed(() =>
  isSet.value || props.placeholder !== undefined ? String(effective.value) : '—',
)

// Editable text mirror of `display`. While the field is focused, typing
// diverges it from the (read-only) computed; `dirty` marks that divergence
// so blur knows whether to parse/commit or leave things alone. Resyncs
// from `display` whenever the value changes externally and the field
// isn't focused (e.g. after a +/- click or a parent-driven update); in
// strict mode whenever nothing is being typed, focused or not.
const draft = ref(display.value)
const focused = ref(false)
const dirty = ref(false)
watch(display, (v) => {
  if (props.strict ? !dirty.value : !focused.value) {
    draft.value = v
    dirty.value = false
  }
})

function clamp(n: number) {
  return Math.min(props.max, Math.max(props.min, n))
}

function stepBy(delta: number) {
  if (props.disabled) return
  const next = clamp(Number((effective.value + delta * props.step).toFixed(12)))
  draft.value = String(next)
  dirty.value = false
  emit('update:modelValue', next)
}
function reset() {
  if (props.disabled) return
  emit('update:modelValue', null)
}

function onInput(event: Event) {
  if (props.disabled) return
  const raw = (event.target as HTMLInputElement).value
  draft.value = raw
  dirty.value = true
  // Strict mode checks typed text on Enter or blur only.
  if (props.strict) return
  const trimmed = raw.trim()
  const parsed = Number(trimmed)
  // Empty/non-numeric input while typing is left uncommitted (no emit) so
  // the user can keep typing (e.g. clearing a digit mid-edit); blur is
  // what finalizes or falls back.
  if (trimmed !== '' && Number.isFinite(parsed)) {
    emit('update:modelValue', clamp(parsed))
  }
}

function onKeydown(event: KeyboardEvent) {
  if (props.disabled) return
  if (event.key === 'ArrowUp') {
    event.preventDefault()
    stepBy(1)
  } else if (event.key === 'ArrowDown') {
    event.preventDefault()
    stepBy(-1)
  } else if (event.key === 'Enter' && props.strict && dirty.value) {
    event.preventDefault()
    commitTyped()
  }
}

/** Strict mode: emit the typed number when it lies within [min, max],
 *  otherwise report the typed text. Empty text restores the current value. */
function commitTyped() {
  const typed = draft.value.trim()
  const parsed = Number(typed)
  if (typed === '') {
    draft.value = display.value
    dirty.value = false
  } else if (Number.isFinite(parsed) && parsed >= props.min && parsed <= props.max) {
    draft.value = String(parsed)
    dirty.value = false
    emit('update:modelValue', parsed)
  } else {
    emit('invalid', typed)
  }
}

function onFocus() { focused.value = true }
function onBlur() {
  focused.value = false
  if (props.disabled) return
  if (!dirty.value) return // untouched (e.g. tab-through) — don't emit
  if (props.strict) {
    commitTyped()
    return
  }
  const trimmed = draft.value.trim()
  const parsed = Number(trimmed)
  const next = trimmed !== '' && Number.isFinite(parsed) ? clamp(parsed) : effective.value
  draft.value = String(next)
  dirty.value = false
  emit('update:modelValue', next)
}
</script>

<template>
  <div class="num-stepper">
    <div class="group">
      <button
        type="button"
        data-testid="stepper-dec"
        :disabled="disabled || effective <= min"
        :aria-label="t('ui.numberStepper.decrease')"
        :aria-describedby="ariaDescribedby"
        :aria-busy="ariaBusy"
        @click="stepBy(-1)"
      >
        <div class="i-carbon-subtract"></div>
      </button>
      <input
        class="val"
        :class="{ 'is-placeholder': !isSet }"
        type="text"
        inputmode="numeric"
        data-testid="stepper-value"
        :value="draft"
        :disabled="disabled"
        :aria-label="ariaLabel || t('ui.numberStepper.value')"
        :aria-describedby="ariaDescribedby"
        :aria-busy="ariaBusy"
        :aria-invalid="ariaInvalid"
        @input="onInput"
        @focus="onFocus"
        @blur="onBlur"
        @keydown="onKeydown"
      >
      <button
        type="button"
        data-testid="stepper-inc"
        :disabled="disabled || effective >= max"
        :aria-label="t('ui.numberStepper.increase')"
        :aria-describedby="ariaDescribedby"
        :aria-busy="ariaBusy"
        @click="stepBy(1)"
      >
        <div class="i-carbon-add"></div>
      </button>
    </div>
    <button
      v-if="isSet && showReset"
      type="button"
      class="reset"
      data-testid="stepper-reset"
      :disabled="disabled"
      :title="t('ui.numberStepper.reset')"
      :aria-label="t('ui.numberStepper.reset')"
      :aria-describedby="ariaDescribedby"
      :aria-busy="ariaBusy"
      @click="reset"
    >
      <div class="i-carbon-close"></div>
    </button>
  </div>
</template>

<style scoped>
.num-stepper { display: inline-flex; align-items: center; gap: 0.35rem; max-width: 100%; }
.group {
  display: inline-flex; align-items: stretch; overflow: hidden;
  background: var(--admin-bg); border: 1px solid var(--admin-border); border-radius: 7px;
}
.group button {
  width: 1.9rem; display: flex; align-items: center; justify-content: center;
  background: transparent; border: 0; color: var(--admin-muted); cursor: pointer;
  font-size: 0.72rem; padding: 0.4rem 0; transition: background 0.12s, color 0.12s;
}
.group button:not(:disabled):hover { background: var(--admin-accent-soft); color: var(--admin-accent-text); }
/* The group clips what overflows it, so the focus ring is drawn inside the button. */
.group button:focus-visible { outline-offset: -2px; }
.group button:disabled { opacity: 0.35; cursor: default; }
.val {
  min-width: 2.6rem; display: flex; align-items: center; justify-content: center;
  font-size: 0.8rem; font-weight: 600; color: var(--admin-fg); font-family: inherit;
  text-align: center; background: transparent; border: 0; outline: none;
  border-left: 1px solid var(--admin-border); border-right: 1px solid var(--admin-border);
  padding: 0 0.3rem;
}
.val.is-placeholder { color: var(--admin-muted); font-weight: 400; }
.val:focus { background: var(--admin-accent-soft); }
.val:disabled { opacity: 0.5; cursor: default; }
.reset {
  width: 1.4rem; height: 1.4rem; display: flex; align-items: center; justify-content: center;
  background: transparent; border: 0; border-radius: 5px; color: var(--admin-muted);
  cursor: pointer; font-size: 0.68rem; transition: background 0.12s, color 0.12s;
}
.reset:hover:not(:disabled) { background: var(--admin-accent-soft); color: var(--admin-fg); }
.reset:disabled { opacity: 0.35; cursor: default; }
/* Phones: every tap area is 44 x 44 px. */
@media (max-width: 700px) {
  .group button { width: 44px; height: 44px; padding: 0; font-size: 1rem; }
  .val { min-width: 56px; min-height: 44px; }
  .reset { width: 44px; height: 44px; font-size: 0.9rem; }
}
</style>
