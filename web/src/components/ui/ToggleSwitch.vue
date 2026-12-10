<script setup lang="ts">
const props = withDefaults(defineProps<{
  modelValue: boolean
  /** 'emerald' is a fixed (non-theme-token) green, for switches that live on
   *  an always-dark instrument surface (e.g. the firewall cockpit) rather
   *  than normal admin chrome — 'indigo' would pull in the user's admin
   *  accent seed, which doesn't belong on a surface that's deliberately
   *  exempt from theme tokens. */
  color?: 'indigo' | 'amber' | 'emerald'
  /** Accessible name — required whenever the switch has no adjacent visible
   *  label text (e.g. popover rows that only show the label once). Declared
   *  as a real prop (rather than relying on bare attr fallthrough) so it's
   *  typed and documented; template still binds `:aria-label` explicitly
   *  below, so existing call sites that already pass `:aria-label="..."`
   *  keep working unchanged — Vue resolves the kebab-case attribute to this
   *  prop instead of falling through once the prop is declared. */
  ariaLabel?: string
  /** Real `disabled` attribute — blocks both click and keyboard activation
   *  natively (a disabled button can't receive focus), plus a matching
   *  guard on the emit itself so mounted tests (which dispatch events
   *  directly on the node, bypassing focus/disabled gating) can't slip a
   *  toggle through either. Replaces the older `op-40 pointer-events-none`
   *  wrapper-div hack some call sites used, which dimmed the row visually
   *  but never stopped keyboard activation. */
  disabled?: boolean
}>(), {
  color: 'indigo',
  disabled: false,
})

const emit = defineEmits<{
  'update:modelValue': [value: boolean]
}>()

const colorClass: Record<string, string> = {
  indigo: 'bg-admin-accent',
  amber: 'bg-amber-400',
  emerald: 'bg-emerald-500',
}

function toggle() {
  if (props.disabled) return
  emit('update:modelValue', !props.modelValue)
}
</script>

<template>
  <button
    type="button"
    role="switch"
    :aria-checked="modelValue"
    :aria-label="ariaLabel"
    :disabled="disabled"
    class="toggle-switch relative inline-flex h-5 w-9 shrink-0 cursor-pointer rounded-full border-none transition-colors disabled:opacity-50 disabled:cursor-not-allowed"
    :class="modelValue ? colorClass[color] : 'bg-admin-border'"
    @click="toggle"
  >
    <span
      class="toggle-switch__knob pointer-events-none absolute inset-y-0 my-auto h-4 w-4 rounded-full bg-admin-surface shadow transition-transform"
      :class="modelValue ? 'left-[calc(100%-1.125rem)]' : 'left-0.5'"
    ></span>
  </button>
</template>

<style scoped>
/* Phones: a transparent area around the 36 x 20 px switch makes the tap
   target at least 44 x 44 px without moving the layout. */
@media (max-width: 700px) {
  .toggle-switch::before { content: ""; position: absolute; inset: -12px -4px; }
}
/* Off, the track (--admin-border) and the knob (--admin-surface, set off by
   its shadow) sit at about 1.2:1 against a dark card, and the shadow does not
   show on dark. In dark mode the off switch is an outlined track on the
   surface with a knob in the control border colour, both 3:1 against it. */
[data-admin-theme="dark"] .toggle-switch[aria-checked="false"] {
  background: var(--admin-surface);
  box-shadow: inset 0 0 0 1px var(--admin-control-border);
}
[data-admin-theme="dark"] .toggle-switch[aria-checked="false"] .toggle-switch__knob {
  background: var(--admin-control-border);
  box-shadow: none;
}
</style>
