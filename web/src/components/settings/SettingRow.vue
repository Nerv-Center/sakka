<script setup lang="ts">
/**
 * One setting as one row: label + description left, control right. The
 * control, the badges and the commit mode come from the settings manifest;
 * the page only names the key and passes the stored value. Status text
 * (Saved. Undo, an error with Retry) lives in the description line; the
 * icon lives in the input's reserved slot; nothing reflows.
 */
import { computed, nextTick, ref, useId, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useOperator } from '@/composables/useOperator'
import { manifestEntry, controlFor, enumOptions } from '@/settings/manifest'
import type { SettingScopeRef } from '@/settings/scope'
import { useSettingCommit, type CommitMode, type ConfirmRequest } from '@/composables/useSettingCommit'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import SegmentedControl from '@/components/ui/SegmentedControl.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import NumberStepper from '@/components/ui/NumberStepper.vue'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import ConfirmChoice from '@/components/ui/ConfirmChoice.vue'
import Badge from '@/components/ui/Badge.vue'

const props = withDefaults(defineProps<{
  keyName: string
  scope: SettingScopeRef
  initialValue: unknown
  label?: string
  description?: string
  format?: 'mono'
  multiline?: boolean
  /** Keep labels above full-width controls, independent of the input type. */
  layout?: 'responsive' | 'stacked'
  placeholder?: string
  disabledReason?: string
  disabled?: boolean
  commitMode?: CommitMode
  undoable?: boolean
  confirmWhen?: (next: unknown, current: unknown) => ConfirmRequest | null | Promise<ConfirmRequest | null>
  commitFn?: (next: unknown, chosen: boolean) => Promise<void>
  inheritsFrom?: string
  instanceDefault?: unknown
  secretSet?: boolean
  numericMin?: number
  numericMax?: number
  numericStep?: number
  /** The value the instance uses while this number is unset; shown muted. */
  numericPlaceholder?: number
  /** Check a typed number on Enter or blur and show an error for one
   *  outside the bounds, or not whole for an integer setting, instead of
   *  saving a clamped value. */
  numericStrict?: boolean
  control?: 'text' | 'textarea' | 'toggle'
}>(), { multiline: false, disabled: false, numericStrict: false })

const emit = defineEmits<{ committed: [next: unknown]; failed: [cause: unknown] }>()
const { t, te } = useI18n()
const { isOperator } = useOperator()

// A non-manifest row (profile display name) names its control directly and
// gets no manifest-derived badges or bounds.
const stacked = computed(() => props.multiline || props.layout === 'stacked')
const entry = computed(() => (props.control ? null : manifestEntry(props.keyName)))
const control = computed(() => props.control ?? controlFor(entry.value!, { multiline: props.multiline }))
const flags = computed<readonly string[]>(() => entry.value?.flags ?? [])
const allowed = computed(() => (entry.value ? enumOptions(entry.value) : []))
const numMin = computed(() => props.numericMin ?? entry.value?.type.min ?? 0)
const numMax = computed(() => props.numericMax ?? entry.value?.type.max ?? 999999)
const numStep = computed(() => props.numericStep ?? (entry.value?.type.kind === 'float' ? 0.1 : 1))
const wholeNumbers = computed(() => entry.value?.type.kind === 'uint' || entry.value?.type.kind === 'int')
/** A typed number `numericStrict` refused; nothing was sent for it. */
const inputError = ref('')
const mode = computed<CommitMode>(() => props.commitMode ?? ((control.value === 'text' || control.value === 'textarea') ? 'text' : 'atomic'))
const isSpace = computed(() => props.scope.kind === 'space')
const inheritsFrom = computed(() => props.inheritsFrom ?? entry.value?.inherits_instance)
const inheritable = computed(() => isSpace.value && !!inheritsFrom.value)
/** Override was chosen on an inherited row and nothing is saved yet: the
 *  control holds the inherited value and its first change saves the
 *  override. Cancel or Escape goes back to inherited. */
const overriding = ref(false)

const c = useSettingCommit<unknown>({
  scope: props.scope,
  key: props.keyName,
  initial: props.initialValue,
  mode: mode.value,
  undoable: props.undoable,
  commitFn: props.commitFn,
  canCommit: () => !disabled.value,
  onFailure: (cause) => emit('failed', cause),
  confirmWhen: props.confirmWhen,
  fallbackError: t('settings.row.couldNotSave'),
  // Must never throw: commit() rejects if this hook does.
  onSuccess: (next) => { overriding.value = false; emit('committed', next) },
})
/** Whether the checkbox of the open question is ticked. */
const chosen = ref(false)
watch(c.pendingConfirm, () => { chosen.value = false })
// The page may reload the scope (e.g. after an import). A clean saved field
// accepts the imported value too, while a newer local text draft stays put.
watch(() => props.initialValue, (v) => {
  const clean = Object.is(c.value.value, c.stored.value)
  if ((c.state.value === 'idle' || c.state.value === 'saved') && clean) {
    c.stored.value = v
    c.value.value = v
    if (c.state.value === 'saved') c.clear()
  }
})

const fieldKey = computed(() => `settings.fields.${props.keyName}`)
const labelText = computed(() => props.label ?? t(`${fieldKey.value}.label`))
const baseDescription = computed(() => {
  if (props.description !== undefined) return props.description
  return te(`${fieldKey.value}.description`) ? t(`${fieldKey.value}.description`) : ''
})
/** A manifest enum value whose string has not landed yet reads as the raw
 *  value, not as the unresolved i18n path. */
const optionLabel = (v: string) => {
  const key = `${fieldKey.value}.options.${v === '' ? 'none' : v}`
  if (te(key)) return t(key)
  return v === '' ? t('settings.row.none') : v
}
const segmentOptions = computed(() => allowed.value.map(v => ({ value: v, label: optionLabel(v) })))
// The unset option names the value in effect and heads the list.
const selectOptions = computed(() => {
  const options = allowed.value.map(v => ({ name: optionLabel(v), slug: v }))
  return [...options.filter(o => o.slug === ''), ...options.filter(o => o.slug !== '')]
})

const inherited = computed(() => inheritable.value && (c.value.value === null || c.value.value === undefined))
const operatorLocked = computed(() => flags.value.includes('operator_only') && !isOperator.value)
const disabled = computed(() => props.disabled || !!props.disabledReason || operatorLocked.value)
watch(disabled, (locked) => {
  if (!locked) return
  if (c.pendingConfirm.value) c.confirmCancel()
  cancelOverride()
})
const effectiveValue = computed(() => inherited.value && props.instanceDefault !== undefined ? props.instanceDefault : c.value.value)
/** An instance default with no value reads as None rather than a blank. */
const instanceDefaultText = computed(() =>
  props.instanceDefault === '' || props.instanceDefault === null ? t('settings.row.noValue') : String(props.instanceDefault))
const controlDisabled = computed(() => disabled.value || (inherited.value && !overriding.value) || c.busy.value)
const restart = computed(() => flags.value.includes('restart_required'))
const secret = computed(() => flags.value.includes('secret'))
const descriptionId = useId()
const inputEl = ref<HTMLInputElement | HTMLTextAreaElement | null>(null)
const controlAttrs = computed(() => ({
  'aria-label': labelText.value,
  'aria-describedby': descriptionId,
  'aria-busy': c.busy.value ? 'true' as const : undefined,
  'aria-invalid': c.state.value === 'error' || inputError.value ? 'true' as const : undefined,
}))

/** The server names the key in front of a refused value's reason
 *  (`'base_url': must …`). The row already shows which setting it is, so
 *  its own key is left out; a prefix naming another key stays. */
const commitError = computed(() => {
  const ownKey = `'${props.keyName}': `
  return c.error.value.startsWith(ownKey) ? c.error.value.slice(ownKey.length) : c.error.value
})

/** What the description line says right now, by state. */
const descriptionText = computed(() => {
  if (props.disabledReason) return props.disabledReason
  if (operatorLocked.value) return t('investigations.operatorRequired')
  if (inputError.value) return t('settings.row.notSaved', { message: inputError.value })
  if (c.state.value === 'error') return t('settings.row.notSaved', { message: commitError.value })
  if (c.state.value === 'saved') return t('settings.row.saved')
  if (inherited.value && props.instanceDefault !== undefined) return t('settings.row.instanceDefault', { value: instanceDefaultText.value })
  return baseDescription.value
})

const iconName = computed<'spinner' | 'tick' | 'warning' | null>(() => {
  if (c.state.value === 'saving') return 'spinner'
  if (c.state.value === 'saved' && c.tick.value) return 'tick'
  if (c.state.value === 'error') return 'warning'
  return null
})

/** Ring colour follows the commit state; `input-base` is ring-based, so a
 *  border utility here would paint nothing. */
const inputStateClass = computed(() =>
  c.state.value === 'error' ? 'ring-admin-danger' : c.state.value === 'saved' ? 'ring-admin-success' : 'hover:ring-admin-muted',
)

function onTextKeydown(e: KeyboardEvent) {
  if (e.isComposing) return
  if (e.key === 'Enter' && !(props.multiline && !e.ctrlKey && !e.metaKey)) { e.preventDefault(); void c.commit(c.value.value) }
  if (e.key === 'Escape') { c.revert(); inputEl.value?.blur() }
}
function onTextInput(e: Event) {
  c.value.value = (e.target as HTMLInputElement | HTMLTextAreaElement).value
  if (c.state.value === 'error') c.clear()
}
function onTextBlur() { if (c.state.value !== 'error') void c.commit(c.value.value) }
function rejectNumber() {
  const range = { min: numMin.value, max: numMax.value }
  inputError.value = t(wholeNumbers.value ? 'settings.row.wholeNumberRange' : 'settings.row.numberRange', range)
}
function commitNumber(v: number | null) {
  if (props.numericStrict && v !== null) {
    if (wholeNumbers.value && !Number.isInteger(v)) {
      rejectNumber()
      return
    }
    inputError.value = ''
  }
  void c.commit(v ?? numMin.value)
}
/** The row's one inherit action, by state: Override on an inherited row,
 *  Cancel while an override is chosen but not saved, Reset to inherited on a
 *  saved override. One button, so keyboard focus survives the change. */
const inheritAction = computed<'override' | 'cancel' | 'reset'>(() =>
  overriding.value ? 'cancel' : inherited.value ? 'override' : 'reset')
const inheritActionLabel = computed(() => ({
  override: t('settings.row.override'),
  cancel: t('settings.row.cancel'),
  reset: t('settings.row.reset'),
})[inheritAction.value])
const inheritActionEl = ref<HTMLButtonElement | null>(null)

function cancelOverride() {
  if (!overriding.value || c.busy.value || c.pendingConfirm.value) return
  overriding.value = false
  c.revert()
}
function runInheritAction() {
  if (inheritAction.value === 'override') overriding.value = true
  else if (inheritAction.value === 'cancel') cancelOverride()
  else void c.commit(null)
}
function onRowEscape(e: KeyboardEvent) {
  if (e.isComposing || !overriding.value) return
  cancelOverride()
  // The control is disabled again, so focus moves to Override.
  void nextTick(() => inheritActionEl.value?.focus())
}
</script>

<template>
  <div
    class="setting-row grid items-center gap-x-6 py-2.75 border-t border-admin-border first:border-t-0 first:pt-1"
    :class="[multiline && 'setting-row--multiline', stacked ? 'setting-row--stacked grid-cols-1 gap-y-1.5' : 'grid-cols-[minmax(0,1fr)_auto]']"
    :data-setting-id="keyName"
    :data-state="c.state.value"
    @keydown.esc="onRowEscape"
  >
    <div class="min-w-0">
      <div class="text-[13.5px] text-admin-fg flex items-center gap-1.5 flex-wrap">
        <span>{{ labelText }}</span>
        <Badge v-if="restart" variant="warning" size="xs" data-badge="restart">{{ t('settings.row.restart') }}</Badge>
        <Badge v-if="secret" :variant="secretSet ? 'emerald' : 'gray'" size="xs" data-badge="secret">
          {{ secretSet ? t('settings.row.secretSet') : t('settings.row.secretNotSet') }}
        </Badge>
        <Badge v-if="inheritable" :variant="inherited ? 'gray' : 'indigo'" size="xs" data-badge="inherit">
          {{ inherited ? t('settings.row.inherited') : t('settings.row.overridden') }}
        </Badge>
      </div>
      <div
        class="grid text-xs min-h-[1lh] mt-0.5"
        :class="c.state.value === 'error' || inputError ? 'text-admin-danger-text' : c.state.value === 'saved' ? 'text-admin-success-text' : 'text-admin-muted'"
      >
        <span aria-hidden="true" class="invisible col-start-1 row-start-1">{{ baseDescription }}</span>
        <span :id="descriptionId" data-description aria-live="polite" class="col-start-1 row-start-1">
        {{ descriptionText }}<template v-if="c.state.value === 'saved'">. <button type="button" class="link-inline" data-action="undo" :disabled="disabled" @click="c.undo()">{{ t('settings.row.undo') }}</button>
        </template>
        <template v-else-if="c.state.value === 'error' && !inputError">
          <button type="button" class="link-inline ml-1" data-action="retry" :disabled="disabled" @click="c.retry()">{{ t('settings.row.retry') }}</button>
        </template>
        <!-- mousedown.prevent keeps focus in a text field, whose blur would
             otherwise save its draft before Cancel or Reset runs. -->
        <button
          v-if="inheritable && !disabled"
          ref="inheritActionEl"
          type="button"
          class="link-inline ml-1"
          :data-action="inheritAction"
          :disabled="c.busy.value"
          @mousedown.prevent
          @click="runInheritAction"
        >{{ inheritActionLabel }}</button>
        </span>
      </div>
    </div>

    <div class="setting-row__control flex items-center gap-2 min-w-0" :class="stacked ? 'justify-start' : 'justify-end'">
      <slot :value="effectiveValue" :commit="(v: unknown) => c.commit(v)" :busy="c.busy.value" :disabled="controlDisabled" :control-attrs="controlAttrs">
        <ToggleSwitch
          v-if="control === 'toggle'"
          :model-value="effectiveValue === true"
          :disabled="controlDisabled"
          v-bind="controlAttrs"
          :class="c.busy.value ? 'opacity-70' : ''"
          @update:model-value="c.commit($event)"
        />
        <SegmentedControl
          v-else-if="control === 'segmented'"
          :model-value="String(effectiveValue ?? '')"
          :options="segmentOptions"
          :disabled="controlDisabled"
          v-bind="controlAttrs"
          @update:model-value="c.commit($event)"
        />
        <SearchSelect
          v-else-if="control === 'select'"
          :model-value="String(effectiveValue ?? '')"
          :options="selectOptions"
          :disabled="controlDisabled"
          v-bind="controlAttrs"
          :searchable="false"
          :clearable="false"
          size="sm"
          @update:model-value="c.commit($event as string)"
        />
        <NumberStepper
          v-else-if="control === 'stepper'"
          :model-value="typeof effectiveValue === 'number' ? effectiveValue : null"
          :min="numMin"
          :max="numMax"
          :step="numStep"
          :placeholder="numericPlaceholder"
          :show-reset="false"
          :strict="numericStrict"
          :disabled="controlDisabled"
          :aria-label="labelText"
          :aria-describedby="descriptionId"
          :aria-busy="c.busy.value ? 'true' : undefined"
          :aria-invalid="c.state.value === 'error' || inputError ? 'true' : undefined"
          @update:model-value="commitNumber"
          @invalid="rejectNumber"
        />
        <div v-else class="relative" :class="stacked ? 'w-full' : 'w-80 max-w-full'">
          <textarea
            v-if="control === 'textarea'"
            ref="inputEl"
            :value="String(effectiveValue ?? '')"
            :placeholder="placeholder"
            :disabled="controlDisabled"
            v-bind="controlAttrs"
            rows="3"
            class="input-base resize-y pr-8"
            :class="[format === 'mono' ? 'font-mono' : '', inputStateClass]"
            @input="onTextInput"
            @keydown="onTextKeydown"
            @blur="onTextBlur"
          ></textarea>
          <input
            v-else
            ref="inputEl"
            type="text"
            :value="String(effectiveValue ?? '')"
            :placeholder="placeholder"
            :disabled="controlDisabled"
            v-bind="controlAttrs"
            class="input-base pr-8"
            :class="[format === 'mono' ? 'font-mono' : '', inputStateClass]"
            @input="onTextInput"
            @keydown="onTextKeydown"
            @blur="onTextBlur"
          >
          <span
            data-slot-icon
            :data-icon="iconName ?? 'none'"
            aria-hidden="true"
            class="absolute right-2 top-1/2 -translate-y-1/2 w-4.5 h-4.5 pointer-events-none"
            :class="iconName === 'tick' ? 'text-admin-success-text' : iconName === 'warning' ? 'text-admin-danger-text' : 'text-admin-muted'"
          >
            <span v-if="iconName === 'spinner'" class="i-carbon-circle-dash block w-4.5 h-4.5 motion-safe:animate-spin" />
            <span v-else-if="iconName === 'tick'" class="i-carbon-checkmark block w-4.5 h-4.5" />
            <span v-else-if="iconName === 'warning'" class="i-carbon-warning-alt block w-4.5 h-4.5" />
          </span>
        </div>
      </slot>
    </div>

    <ConfirmModal
      v-if="c.pendingConfirm.value"
      :title="c.pendingConfirm.value.title"
      :message="c.pendingConfirm.value.message"
      :details="c.pendingConfirm.value.details"
      :confirm-label="c.pendingConfirm.value.confirmLabel"
      :variant="c.pendingConfirm.value.variant ?? 'danger'"
      :loading="c.busy.value"
      @confirm="c.confirmProceed(chosen)"
      @cancel="c.confirmCancel()"
    >
      <template v-if="c.pendingConfirm.value.choice" #content>
        <ConfirmChoice v-model="chosen" v-bind="c.pendingConfirm.value.choice" />
      </template>
    </ConfirmModal>
  </div>
</template>

<style scoped>
.setting-row {
  container-name: setting-row;
  container-type: inline-size;
}

.link-inline { color: var(--admin-accent); text-decoration: underline; text-underline-offset: 2px; background: none; border: 0; padding: 0; font: inherit; cursor: pointer; }
.link-inline:hover { text-decoration-thickness: 2px; }
.link-inline:active { opacity: 0.75; }
.link-inline:focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; border-radius: 3px; }

/* Rows respond to the space the nested shells actually leave them, rather
   than the viewport. This also covers a narrow editor panel on a wide screen. */
@container setting-row (max-width: 36rem) {
  .setting-row > :first-child { grid-column: 1 / -1; }
  .setting-row__control {
    grid-column: 1 / -1;
    width: 100%;
    max-width: 100%;
    margin-top: 0.25rem;
    justify-content: flex-start;
  }
  .setting-row__control > * { max-width: 100%; }
}
</style>
