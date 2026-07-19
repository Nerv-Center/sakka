<script setup lang="ts">
/**
 * The rail + content frame shared by every settings surface (admin hub,
 * editor settings, profile — see mockups/settings-shell-ia.html). The
 * rail is always dark regardless of the active admin theme — that's the
 * product's visual signature — driven by the --admin-rail-* tokens,
 * which don't flip with light/dark mode (see admin-tokens.css).
 *
 * Dependency-light by design: no router coupling (emits `navigate` /
 * `jump`, the page decides what to do with them) and no save-context
 * coupling (pages keep owning their own SaveFooter).
 */
import SettingsSearch, { type SettingsSearchEntry } from './SettingsSearch.vue'

export interface ShellSection {
  id: string
  label: string
  /** UnoCSS icon class, e.g. 'i-carbon-settings'. */
  icon?: string
}

defineProps<{
  sections: ShellSection[]
  activeId: string
  /** Rail eyebrow, e.g. "Instance settings" / "Your editor settings". */
  scopeLabel: string
  /** Rail footer, e.g. "8 sections · from the settings manifest". Omit to hide the footer region. */
  footLabel?: string
  /** Omit to hide the search box entirely. */
  searchIndex?: SettingsSearchEntry[]
  /** Text for the search box's idle-state keyboard-shortcut chip, e.g. "Ctrl K". Passed through to SettingsSearch, which renders it only when given — omit while no global shortcut is wired. */
  shortcutHint?: string
}>()

const emit = defineEmits<{
  navigate: [id: string]
  jump: [entry: SettingsSearchEntry]
  /** Forwarded from SettingsSearch on every keystroke — for surfaces (the
   *  editor settings page) that drive their own live content-pane filtering
   *  in step with the rail's search box. Most pages (the admin hub) ignore
   *  it and rely on `jump` alone. */
  'query-change': [query: string]
}>()
</script>

<template>
  <div class="shell grid grid-cols-[232px_1fr] min-h-[620px] bg-admin-surface border border-admin-border rounded-[10px]">
    <aside class="shell-rail relative flex flex-col gap-0.5 py-3.5 px-2.5 sticky top-0 rounded-l-[10px] bg-admin-rail-bg text-admin-rail-fg">
      <div class="shell-scope text-[10px] tracking-[0.14em] uppercase text-[#cdd6f48c] px-2.5 pt-0.5 pb-2.5">{{ scopeLabel }}</div>

      <SettingsSearch
        v-if="searchIndex"
        :index="searchIndex"
        :shortcut-hint="shortcutHint"
        @jump="emit('jump', $event)"
        @query-change="emit('query-change', $event)"
      />

      <button
        v-for="section in sections"
        :key="section.id"
        type="button"
        class="rail-item flex items-center gap-[9px] text-left py-[7px] px-2.5 rounded-[7px] text-[13.5px] text-admin-rail-fg cursor-pointer transition-colors"
        :class="section.id === activeId ? 'on bg-admin-rail-accent-soft' : 'hover:bg-white/5'"
        :aria-current="section.id === activeId ? 'page' : undefined"
        :data-testid="`shell-rail-item-${section.id}`"
        @click="emit('navigate', section.id)"
      >
        <span v-if="section.icon" :class="section.icon" class="glyph w-[15px] text-[13px] text-center opacity-60 shrink-0"></span>
        <span class="truncate">{{ section.label }}</span>
      </button>

      <div v-if="footLabel" class="rail-foot mt-auto p-2.5 text-[11px] text-[#cdd6f473]">{{ footLabel }}</div>
    </aside>

    <div class="shell-content relative min-w-0 rounded-r-[10px] pt-[26px] px-[30px] pb-[90px]">
      <slot />
    </div>
  </div>
</template>

<style scoped>
/* Grid template + collapse breakpoint only — every other visual is a
   UnoCSS utility. 760px matches the approved mockup's media query
   exactly; it doesn't line up with any default Tailwind/UnoCSS
   breakpoint, so it's expressed as real CSS here rather than gambled on
   an arbitrary-variant selector (mirrors web/src/pages/AddonsPage.vue's
   .layout / @media pattern for the same kind of one-off breakpoint). */
@media (max-width: 760px) {
  .shell { grid-template-columns: 1fr; }
  .shell-rail { flex-direction: row; flex-wrap: wrap; }
  .rail-foot { display: none; }
}
</style>
