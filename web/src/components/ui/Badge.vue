<script setup lang="ts">
import { computed } from 'vue'

const props = defineProps<{
  variant: string
  size?: 'sm' | 'xs'
  /** Render a leading status dot (used by the post-status pills). */
  dot?: boolean
}>()

// Token-driven variants use a color-mix() treatment defined in <style>
// below, so they read correctly in BOTH light and dark — the underlying
// tokens (--admin-success/warning/accent) are mode-independent constants. A
// fixed light pill (bg-emerald-50 …) looks washed-out on a dark surface,
// which is why these are special-cased. Covers the post-status pills
// (published/draft/scheduled) and `warning`: UnoCSS's `/NN` opacity suffix
// is a no-op on colors declared as bare `var(--x)` strings (also true of
// `bg-admin-accent/90` and `border-admin-accent/40` elsewhere — those just
// happen to be low-impact since they degrade to their own full-opacity
// base), so `bg-admin-warning/15` would draw the fill at full opacity,
// the same colour as the warning text on it. color-mix() mixes these tokens
// into the surface colour instead, an opaque fill that looks the same on a
// hovered or selected row as on a plain one.
const TOKEN_DRIVEN = new Set(['published', 'draft', 'scheduled', 'warning', 'allow', 'block', 'private'])
const isTokenDriven = computed(() => TOKEN_DRIVEN.has(props.variant))

// theme-palette-file: the remaining named variants are content/colour
// palettes, not admin chrome: light pills (bg-*-50 + text-*-NNN) here, with
// their dark-mode pills in <style> below.
const variantClasses: Record<string, string> = {
  pinned:   'bg-indigo-50 text-indigo-700',
  unlisted: 'bg-admin-accent-soft text-admin-muted',
  wiki:     'bg-blue-50 text-blue-700',
  notes:    'bg-amber-50 text-amber-700',
  gray:     'bg-admin-accent-soft text-admin-muted',
  indigo:   'bg-indigo-50 text-indigo-700',
  emerald:  'bg-emerald-50 text-emerald-700',
  red:      'bg-red-50 text-red-700',
  orange:   'bg-orange-50 text-orange-700',
  purple:   'bg-purple-50 text-purple-700',
  blue:     'bg-blue-50 text-blue-700',
  rose:     'bg-rose-50 text-rose-700',
  amber:    'bg-amber-50 text-amber-700',
  violet:   'bg-violet-50 text-violet-700',
  teal:     'bg-teal-50 text-teal-700',
}
</script>

<template>
  <span
    class="inline-flex items-center gap-1 rounded-full font-medium align-middle"
    :class="[
      size === 'xs' ? 'px-1.5 py-0.5 text-[10px]' : 'px-2 py-0.5 text-xs',
      `badge--${variant}`,
      isTokenDriven ? null : (variantClasses[variant] ?? 'bg-admin-accent-soft text-admin-muted'),
    ]"
  >
    <span v-if="dot" class="badge-dot" />
    <slot />
  </span>
</template>

<style scoped>
/* Published, draft and warning text use the status text tokens, which read at 4.5:1 or more on the admin surfaces. */
.badge--published { background: color-mix(in srgb, var(--admin-success) 14%, var(--admin-surface)); color: var(--admin-success-text); }
.badge--draft     { background: color-mix(in srgb, var(--admin-warning) 14%, var(--admin-surface)); color: var(--admin-warning-text); }
.badge--scheduled { background: color-mix(in srgb, var(--admin-accent)  16%, var(--admin-surface)); color: var(--admin-accent-text);  }
.badge--warning   { background: color-mix(in srgb, var(--admin-warning) 15%, var(--admin-surface)); color: var(--admin-warning-text); }
/* Firewall rule verdicts (RulesTab.vue) — same token-driven treatment as
   published/draft/scheduled above, so the allow/block pill reads correctly
   in both admin themes instead of the fixed light-only `red`/`emerald`
   variants, which are deliberately non-adapting content palettes. */
.badge--allow     { background: color-mix(in srgb, var(--admin-success) 15%, var(--admin-surface)); color: var(--admin-success-text); }
.badge--block     { background: color-mix(in srgb, var(--admin-danger)  15%, var(--admin-surface)); color: var(--admin-danger-text);  }
/* Private takes a tint of the text colour; the border colour it used to sit on is the text colour in high contrast. */
.badge--private   { background: color-mix(in srgb, var(--admin-fg) 10%, var(--admin-surface)); color: var(--admin-fg); }
.badge-dot { width: 6px; height: 6px; border-radius: 50%; background: currentColor; flex: none; }

[data-admin-theme="dark"] .badge--published { background: color-mix(in srgb, var(--admin-success) 15%, var(--admin-surface)); }

/* Dark mode: the named colour variants are light pills (bg-*-50 with
   text-*-700) that stay pastel on a dark surface. Give them their hue mixed
   into the surface as the fill and its 300 shade as text. */
[data-admin-theme="dark"] .badge--indigo,
[data-admin-theme="dark"] .badge--pinned  { background: color-mix(in srgb, #6366f1 20%, var(--admin-surface)); color: #a5b4fc; }
[data-admin-theme="dark"] .badge--blue,
[data-admin-theme="dark"] .badge--wiki    { background: color-mix(in srgb, #3b82f6 20%, var(--admin-surface)); color: #93c5fd; }
[data-admin-theme="dark"] .badge--amber,
[data-admin-theme="dark"] .badge--notes   { background: color-mix(in srgb, #f59e0b 20%, var(--admin-surface)); color: #fcd34d; }
[data-admin-theme="dark"] .badge--emerald { background: color-mix(in srgb, #10b981 20%, var(--admin-surface)); color: #6ee7b7; }
[data-admin-theme="dark"] .badge--red     { background: color-mix(in srgb, #ef4444 20%, var(--admin-surface)); color: #fca5a5; }
[data-admin-theme="dark"] .badge--orange  { background: color-mix(in srgb, #f97316 20%, var(--admin-surface)); color: #fdba74; }
[data-admin-theme="dark"] .badge--purple  { background: color-mix(in srgb, #a855f7 20%, var(--admin-surface)); color: #d8b4fe; }
[data-admin-theme="dark"] .badge--rose    { background: color-mix(in srgb, #f43f5e 20%, var(--admin-surface)); color: #fda4af; }
[data-admin-theme="dark"] .badge--violet  { background: color-mix(in srgb, #8b5cf6 20%, var(--admin-surface)); color: #c4b5fd; }
[data-admin-theme="dark"] .badge--teal    { background: color-mix(in srgb, #14b8a6 20%, var(--admin-surface)); color: #5eead4; }

/* High contrast: the 900 shade on the light pills and the 200 shade on the dark
   ones, for 7:1 on the same fills. */
[data-contrast="high"][data-admin-theme="light"] .badge--indigo,
[data-contrast="high"][data-admin-theme="light"] .badge--pinned { color: #312e81; }
[data-contrast="high"][data-admin-theme="light"] .badge--blue,
[data-contrast="high"][data-admin-theme="light"] .badge--wiki { color: #1e3a8a; }
[data-contrast="high"][data-admin-theme="light"] .badge--amber,
[data-contrast="high"][data-admin-theme="light"] .badge--notes { color: #78350f; }
[data-contrast="high"][data-admin-theme="light"] .badge--emerald { color: #064e3b; }
[data-contrast="high"][data-admin-theme="light"] .badge--red { color: #7f1d1d; }
[data-contrast="high"][data-admin-theme="light"] .badge--orange { color: #7c2d12; }
[data-contrast="high"][data-admin-theme="light"] .badge--purple { color: #581c87; }
[data-contrast="high"][data-admin-theme="light"] .badge--rose { color: #881337; }
[data-contrast="high"][data-admin-theme="light"] .badge--violet { color: #4c1d95; }
[data-contrast="high"][data-admin-theme="light"] .badge--teal { color: #134e4a; }
[data-contrast="high"][data-admin-theme="dark"] .badge--indigo,
[data-contrast="high"][data-admin-theme="dark"] .badge--pinned { color: #c7d2fe; }
[data-contrast="high"][data-admin-theme="dark"] .badge--blue,
[data-contrast="high"][data-admin-theme="dark"] .badge--wiki { color: #bfdbfe; }
[data-contrast="high"][data-admin-theme="dark"] .badge--amber,
[data-contrast="high"][data-admin-theme="dark"] .badge--notes { color: #fde68a; }
[data-contrast="high"][data-admin-theme="dark"] .badge--emerald { color: #a7f3d0; }
[data-contrast="high"][data-admin-theme="dark"] .badge--red { color: #fecaca; }
[data-contrast="high"][data-admin-theme="dark"] .badge--orange { color: #fed7aa; }
[data-contrast="high"][data-admin-theme="dark"] .badge--purple { color: #e9d5ff; }
[data-contrast="high"][data-admin-theme="dark"] .badge--rose { color: #fecdd3; }
[data-contrast="high"][data-admin-theme="dark"] .badge--violet { color: #ddd6fe; }
[data-contrast="high"][data-admin-theme="dark"] .badge--teal { color: #99f6e4; }
</style>
