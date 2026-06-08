<script setup lang="ts">
/**
 * The Inherited / Overridden block for one inheritable scalar at SPACE scope.
 *
 * Row 1 (always): the setting name, the instance default, and the override
 *   switch. Switch OFF = inheriting (reads "Inherited · <default>", no control).
 *   Switch ON = overriding (reads "Default: <default>" + a Reset link).
 * Row 2 (only when overriding): the editable control.
 *
 * The default stays visible while overriding (you always see what you diverged
 * from). The parent owns the override value; this component emits the new value:
 *   - turning the switch on  → emits the instance default (seed the override)
 *   - editing the control    → emits the edited value
 *   - Reset / switch off      → emits '' (empty string = inherit)
 */
import { computed } from 'vue'
import type { SettingDescriptor } from './settings-registry'
import { isOverridden } from './settings-registry'
import SettingControl from './SettingControl.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'

const props = defineProps<{
  descriptor: SettingDescriptor
  instanceDefault: string
  /** The space's stored override (null/'' = inheriting). */
  override: string | null
  themes?: string[]
}>()

const emit = defineEmits<{ 'update:override': [value: string] }>()

const overriding = computed(() => isOverridden(props.descriptor, props.override))

function onSwitch(on: boolean) {
  // ON → seed the override with the current default; OFF → clear (inherit).
  emit('update:override', on ? props.instanceDefault : '')
}
</script>

<template>
  <div class="inherit-block">
    <!-- Row 1 -->
    <div class="inherit-row1">
      <div class="inherit-label">{{ descriptor.label }}</div>

      <span v-if="!overriding" data-testid="inherit-line" class="inherit-inherited">
        <span class="i-carbon-arrow-down-right inherit-ico"></span>
        Inherited · {{ instanceDefault || '(default)' }}
      </span>
      <span v-else data-testid="inherit-default" class="inherit-default-note">
        Default: {{ instanceDefault || '(default)' }}
        <button data-testid="inherit-reset" class="inherit-reset" @click="emit('update:override', '')">Reset</button>
      </span>

      <ToggleSwitch
        data-testid="inherit-switch"
        class="inherit-switch"
        :model-value="overriding"
        @update:model-value="onSwitch"
      />
    </div>

    <!-- Row 2 (only when overriding) -->
    <div v-if="overriding" class="inherit-row2">
      <SettingControl
        :descriptor="descriptor"
        :model-value="override ?? ''"
        :themes="themes"
        @update:model-value="emit('update:override', $event)"
      />
    </div>

    <p v-if="descriptor.hint" class="inherit-hint">{{ descriptor.hint }}</p>
  </div>
</template>

<style scoped>
.inherit-block { padding: 12px 0; border-bottom: 1px solid var(--admin-border); }
.inherit-block:last-child { border-bottom: none; }
.inherit-row1 { display: flex; align-items: center; gap: 12px; }
.inherit-label { font-size: 13px; font-weight: 500; color: var(--admin-fg); min-width: 160px; }
.inherit-inherited { font-size: 12px; color: var(--admin-muted); display: inline-flex; align-items: center; gap: 5px; }
.inherit-ico { font-size: 13px; opacity: .7; }
.inherit-default-note { font-size: 12px; color: var(--admin-muted); display: inline-flex; align-items: center; gap: 10px; }
.inherit-reset {
  background: transparent; border: none; cursor: pointer; padding: 0;
  font-size: 12px; color: var(--admin-accent);
}
.inherit-switch { margin-left: auto; }
.inherit-row2 { margin-top: 8px; max-width: 360px; }
.inherit-hint { font-size: 11px; color: var(--admin-muted); margin: 6px 0 0; }
</style>
