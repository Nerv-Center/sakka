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
 * coupling; each surface owns its controls and persistence.
 */
import { onMounted, onUnmounted, ref } from 'vue'
import SettingsSearch from './SettingsSearch.vue'
import type { SettingsSearchEntry } from '@/settings/search-entry'

export interface ShellSection {
  id: string
  label: string
  /** UnoCSS icon class, e.g. 'i-carbon-settings'. */
  icon?: string
}

withDefaults(defineProps<{
  sections: ShellSection[]
  activeId: string
  /** Rail eyebrow, e.g. "Instance settings" / "Your editor settings". */
  scopeLabel: string
  /** Rail footer, e.g. "8 sections · from the settings manifest". Omit to hide the footer region. */
  footLabel?: string
  /** Omit to hide the search box entirely. */
  searchIndex?: SettingsSearchEntry[]
  /** Text for the search box's idle-state keyboard-shortcut chip. Defaults
   *  to "/", matching this shell's own '/'-focuses-search hotkey below, so
   *  the chip never advertises a keybinding that doesn't actually work.
   *  Override only if a future consumer wires a different local shortcut. */
  shortcutHint?: string
}>(), {
  shortcutHint: '/',
})

const emit = defineEmits<{
  navigate: [id: string]
  jump: [entry: SettingsSearchEntry]
  /** Forwarded from SettingsSearch on every keystroke — for surfaces (the
   *  editor settings page) that drive their own live content-pane filtering
   *  in step with the rail's search box. Most pages (the admin hub) ignore
   *  it and rely on `jump` alone. */
  'query-change': [query: string]
}>()

const searchRef = ref<{ focus: () => void } | null>(null)

function isEditableTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false
  if (target.isContentEditable) return true
  return target.tagName === 'INPUT' || target.tagName === 'TEXTAREA' || target.tagName === 'SELECT'
}

/**
 * '/' focuses the search box, the familiar GitHub/Slack-style local search
 * shortcut. Deliberately shell-local — not the global Ctrl-K launcher,
 * which is HybridShell's own concern — so it works identically on both
 * consumers (the admin hub and /settings/editor) purely by living here,
 * with no wiring needed at either call site.
 */
function onKeydown(event: KeyboardEvent) {
  if (event.key !== '/') return
  // No shiftKey in the guard: on German-family layouts '/' is Shift+7, so
  // key === '/' with shiftKey held is the only way those keyboards can
  // type it at all. ctrl/meta/alt combos stay reserved for the browser.
  if (event.ctrlKey || event.metaKey || event.altKey) return
  if (isEditableTarget(event.target)) return
  if (!searchRef.value) return
  event.preventDefault()
  searchRef.value.focus()
}

/**
 * On a phone the rail is a strip that scrolls sideways, and the browser
 * does not scroll an item that is only partly past its edge when it gets
 * focus. Scroll it fully into view, so the item and its focus ring show.
 */
function revealRailItem(event: FocusEvent) {
  (event.currentTarget as HTMLElement).scrollIntoView({ block: 'nearest', inline: 'nearest' })
}

onMounted(() => document.addEventListener('keydown', onKeydown))
onUnmounted(() => document.removeEventListener('keydown', onKeydown))
</script>

<template>
  <div class="shell grid grid-cols-[232px_1fr] min-h-[620px] bg-admin-surface border border-admin-border rounded-[10px]">
    <aside class="shell-rail relative flex flex-col gap-0.5 py-3.5 px-2.5 sticky top-0 rounded-l-[10px] bg-admin-rail-bg text-admin-rail-fg [--admin-focus-ring:var(--admin-rail-fg)]">
      <div class="shell-scope text-[10px] tracking-[0.14em] uppercase text-[#cdd6f48c] px-2.5 pt-0.5 pb-2.5">{{ scopeLabel }}</div>

      <SettingsSearch
        v-if="searchIndex"
        ref="searchRef"
        :index="searchIndex"
        :shortcut-hint="shortcutHint"
        @jump="emit('jump', $event)"
        @query-change="emit('query-change', $event)"
      />

      <nav class="rail-items" :aria-label="scopeLabel">
        <button
          v-for="section in sections"
          :key="section.id"
          type="button"
          class="rail-item flex items-center gap-[9px] text-left py-[7px] px-2.5 rounded-[7px] text-[13.5px] text-admin-rail-fg cursor-pointer transition-colors focus-visible:-outline-offset-2"
          :class="section.id === activeId ? 'on bg-admin-rail-accent-soft' : 'hover:bg-white/5'"
          :aria-current="section.id === activeId ? 'page' : undefined"
          :data-testid="`shell-rail-item-${section.id}`"
          @click="emit('navigate', section.id)"
          @focus="revealRailItem"
        >
          <span v-if="section.icon" :class="section.icon" class="glyph w-[15px] text-[13px] text-center opacity-60 shrink-0"></span>
          <span class="truncate">{{ section.label }}</span>
        </button>
      </nav>

      <div v-if="footLabel" class="rail-foot mt-auto p-2.5 text-[11px] text-[#cdd6f473]">{{ footLabel }}</div>
    </aside>

    <div class="shell-content relative min-w-0 rounded-r-[10px] pt-[26px] px-[30px] pb-[90px]">
      <slot />
    </div>
  </div>
</template>

<style scoped>
.rail-items { display: flex; flex-direction: column; gap: 2px; }

/* Grid template + collapse breakpoint only — every other visual is a
   UnoCSS utility. 760px matches the approved mockup's media query
   exactly; it doesn't line up with any default Tailwind/UnoCSS
   breakpoint, so it's expressed as real CSS here rather than gambled on
   an arbitrary-variant selector (mirrors web/src/pages/AddonsPage.vue's
   .layout / @media pattern for the same kind of one-off breakpoint). */
@media (max-width: 760px) {
  .shell { grid-template-columns: minmax(0, 1fr); }
  .shell-rail {
    min-width: 0;
    position: sticky;
    z-index: 2;
    padding: 10px 8px 8px;
    border-radius: 10px 10px 0 0;
  }
  .shell-scope { padding-bottom: 6px; }
  .rail-items {
    flex-direction: row;
    gap: 4px;
    overflow-x: auto;
    overscroll-behavior-inline: contain;
    scrollbar-width: thin;
    padding-bottom: 2px;
  }
  .rail-item {
    flex: 0 0 auto;
    white-space: nowrap;
  }
  .shell-content {
    padding: 18px 14px 70px;
    border-radius: 0 0 10px 10px;
  }
  .rail-foot { display: none; }
}
</style>
