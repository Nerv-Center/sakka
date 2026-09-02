<script setup lang="ts">
/**
 * One setting as one row: label + description left, control right. The
 * control, the badges and the commit mode come from the settings manifest;
 * the page only names the key and passes the stored value. Status text
 * (Saved · Undo, an error with Retry) lives in the description line; the
 * icon lives in the input's reserved slot; nothing reflows.
 */
import { computed, ref, useId, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { manifestEntry, controlFor, enumOptions } from '@/settings/manifest'
import type { SettingScopeRef } from '@/settings/scope'
import { scheduleRebuild } from '@/settings/rebuild'
import { useSettingCommit, type ConfirmRequest } from '@/composables/useSettingCommit'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import SegmentedControl from '@/components/ui/SegmentedControl.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import NumberStepper from '@/components/ui/NumberStepper.vue'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import Badge from '@/components/ui/Badge.vue'

const props = withDefaults(defineProps<{
  keyName: string
  scope: SettingScopeRef
  initialValue: unknown
  label?: string
  description?: string
  format?: 'mono'
  multiline?: boolean
  placeholder?: string
  disabledReason?: string
  rebuild?: boolean
  confirmWhen?: (next: unknown, current: unknown) => ConfirmRequest | null
  commitFn?: (next: unknown) => Promise<void>
  inheritsFrom?: string
  instanceDefault?: unknown
  control?: 'text' | 'textarea' | 'toggle'
}>(), { multiline: false, rebuild: false })

const emit = defineEmits<{ committed: [next: unknown] }>()
const { t, te } = useI18n()

// A non-manifest row (profile display name) names its control directly and
// gets no manifest-derived badges or bounds.
const entry = computed(() => (props.control ? null : manifestEntry(props.keyName)))
const control = computed(() => props.control ?? controlFor(entry.value!, { multiline: props.multiline }))
const flags = computed<readonly string[]>(() => entry.value?.flags ?? [])
const allowed = computed(() => (entry.value ? enumOptions(entry.value) : []))
const numMin = computed(() => entry.value?.type.min ?? 0)
const numMax = computed(() => entry.value?.type.max ?? 999999)
const mode = computed(() => (control.value === 'text' || control.value === 'textarea') ? 'text' : 'atomic')
const isSpace = computed(() => props.scope.kind === 'space')
const inheritable = computed(() => isSpace.value && !!props.inheritsFrom)

const c = useSettingCommit<unknown>({
  scope: props.scope,
  key: props.keyName,
  initial: props.initialValue,
  mode: mode.value,
  commitFn: props.commitFn,
  confirmWhen: props.confirmWhen,
  fallbackError: t('settings.row.couldNotSave'),
  // Must never throw: commit() rejects if this hook does.
  onSuccess: (next) => { if (props.rebuild) scheduleRebuild(); emit('committed', next) },
})
// The page may reload the scope (e.g. after an import); follow it when idle.
watch(() => props.initialValue, (v) => { if (c.state.value === 'idle') { c.stored.value = v; c.value.value = v } })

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
const selectOptions = computed(() => allowed.value.map(v => ({ name: optionLabel(v), slug: v })))

const inherited = computed(() => inheritable.value && (c.value.value === null || c.value.value === undefined || c.value.value === ''))
const disabled = computed(() => !!props.disabledReason)
const restart = computed(() => flags.value.includes('restart_required'))
const descriptionId = useId()
const inputEl = ref<HTMLInputElement | HTMLTextAreaElement | null>(null)

/** What the description line says right now, by state. */
const descriptionText = computed(() => {
  if (props.disabledReason) return props.disabledReason
  if (c.state.value === 'error') return t('settings.row.notSaved', { message: c.error.value })
  if (c.state.value === 'saved') return t('settings.row.saved')
  if (inherited.value && props.instanceDefault !== undefined) return t('settings.row.instanceDefault', { value: String(props.instanceDefault) })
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
  if (e.key === 'Enter' && !(props.multiline && !e.ctrlKey && !e.metaKey)) { e.preventDefault(); void c.commit(c.value.value) }
  if (e.key === 'Escape') { c.revert(); inputEl.value?.blur() }
}
function onTextInput(e: Event) {
  c.value.value = (e.target as HTMLInputElement | HTMLTextAreaElement).value
  if (c.state.value === 'error') c.clear()
}
function onTextBlur() { if (c.state.value !== 'error') void c.commit(c.value.value) }
function commitNumber(v: number | null) { void c.commit(v ?? numMin.value) }
function overrideNow() { void c.commit(props.instanceDefault ?? '') }
function resetToInherit() { void c.commit(null) }
</script>

<template>
  <div
    class="setting-row grid items-center gap-x-6 py-2.75 border-t border-admin-border first:border-t-0 first:pt-1"
    :class="multiline ? 'grid-cols-1 gap-y-1.5' : 'grid-cols-[minmax(0,1fr)_auto]'"
    :data-setting-id="keyName"
    :data-state="c.state.value"
  >
    <div class="min-w-0">
      <div class="text-[13.5px] text-admin-fg flex items-center gap-1.5 flex-wrap">
        <span>{{ labelText }}</span>
        <Badge v-if="restart" variant="warning" size="xs" data-badge="restart">{{ t('settings.row.restart') }}</Badge>
        <Badge v-if="inheritable" :variant="inherited ? 'gray' : 'indigo'" size="xs" data-badge="inherit">
          {{ inherited ? t('settings.row.inherited') : t('settings.row.overridden') }}
        </Badge>
      </div>
      <div
        :id="descriptionId"
        data-description
        aria-live="polite"
        class="text-xs min-h-[1lh] mt-0.5"
        :class="c.state.value === 'error' ? 'text-admin-danger' : c.state.value === 'saved' ? 'text-admin-success' : 'text-admin-muted'"
      >
        {{ descriptionText }}
        <template v-if="c.state.value === 'saved'">
          · <button type="button" class="link-inline" data-action="undo" @click="c.undo()">{{ t('settings.row.undo') }}</button>
        </template>
        <template v-else-if="c.state.value === 'error'">
          <button type="button" class="link-inline ml-1" data-action="retry" @click="c.retry()">{{ t('settings.row.retry') }}</button>
        </template>
        <template v-else-if="inheritable && !disabled">
          <button v-if="inherited" type="button" class="link-inline ml-1" data-action="override" @click="overrideNow">{{ t('settings.row.override') }}</button>
          <button v-else type="button" class="link-inline ml-1" data-action="reset" @click="resetToInherit">{{ t('settings.row.reset') }}</button>
        </template>
      </div>
    </div>

    <div class="flex items-center gap-2 min-w-0" :class="multiline ? 'justify-start' : 'justify-end'">
      <slot :value="c.value.value" :commit="(v: unknown) => c.commit(v)" :busy="c.busy.value" :disabled="disabled || inherited">
        <ToggleSwitch
          v-if="control === 'toggle'"
          :model-value="c.value.value === true"
          :disabled="disabled || inherited"
          :aria-label="labelText"
          v-bind="{ 'aria-describedby': descriptionId, 'aria-busy': c.busy.value ? 'true' : undefined }"
          :class="c.busy.value ? 'opacity-70' : ''"
          @update:model-value="c.commit($event)"
        />
        <SegmentedControl
          v-else-if="control === 'segmented'"
          :model-value="String(c.value.value ?? '')"
          :options="segmentOptions"
          :disabled="disabled || inherited || c.busy.value"
          :aria-label="labelText"
          v-bind="{ 'aria-busy': c.busy.value ? 'true' : undefined }"
          @update:model-value="c.commit($event)"
        />
        <SearchSelect
          v-else-if="control === 'select'"
          :model-value="String(c.value.value ?? '')"
          :options="selectOptions"
          :disabled="disabled || inherited || c.busy.value"
          :searchable="false"
          :clearable="false"
          size="sm"
          @update:model-value="c.commit($event as string)"
        />
        <NumberStepper
          v-else-if="control === 'stepper'"
          :model-value="typeof c.value.value === 'number' ? c.value.value : null"
          :min="numMin"
          :max="numMax"
          :show-reset="false"
          :disabled="disabled || inherited || c.busy.value"
          @update:model-value="commitNumber"
        />
        <div v-else class="relative" :class="multiline ? 'w-full' : 'w-80 max-w-full'">
          <textarea
            v-if="control === 'textarea'"
            ref="inputEl"
            :value="String(c.value.value ?? '')"
            :placeholder="placeholder"
            :disabled="disabled"
            :aria-label="labelText"
            :aria-describedby="descriptionId"
            :aria-invalid="c.state.value === 'error' ? 'true' : undefined"
            rows="3"
            class="input-base resize-y pr-8 disabled:opacity-60 disabled:cursor-not-allowed"
            :class="[format === 'mono' ? 'font-mono' : '', inputStateClass]"
            @input="onTextInput"
            @keydown="onTextKeydown"
            @blur="onTextBlur"
          ></textarea>
          <input
            v-else
            ref="inputEl"
            type="text"
            :value="String(c.value.value ?? '')"
            :placeholder="placeholder"
            :disabled="disabled"
            :aria-label="labelText"
            :aria-describedby="descriptionId"
            :aria-invalid="c.state.value === 'error' ? 'true' : undefined"
            class="input-base pr-8 disabled:opacity-60 disabled:cursor-not-allowed"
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
            :class="iconName === 'tick' ? 'text-admin-success' : iconName === 'warning' ? 'text-admin-danger' : 'text-admin-muted'"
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
      :confirm-label="c.pendingConfirm.value.confirmLabel"
      :variant="c.pendingConfirm.value.variant ?? 'danger'"
      :loading="c.busy.value"
      @confirm="c.confirmProceed()"
      @cancel="c.confirmCancel()"
    />
  </div>
</template>

<style scoped>
.link-inline { color: var(--admin-accent); text-decoration: underline; text-underline-offset: 2px; background: none; border: 0; padding: 0; font: inherit; cursor: pointer; }
.link-inline:hover { text-decoration-thickness: 2px; }
.link-inline:active { opacity: 0.75; }
.link-inline:focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; border-radius: 3px; }
</style>
