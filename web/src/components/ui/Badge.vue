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
// the same colour as the warning text on it. color-mix() is the only way
// to get real translucency out of these tokens.
const TOKEN_DRIVEN = new Set(['published', 'draft', 'scheduled', 'warning', 'allow', 'block', 'private'])
const isTokenDriven = computed(() => TOKEN_DRIVEN.has(props.variant))

// theme-palette-file: the remaining named variants are content/colour
// palettes, not admin chrome: light pills (bg-*-50 + text-*-NNN) here, with
// their dark-mode pills in <style> below.
const variantClasses: Record<string, string> = {
  pinned:   'bg-indigo-50 text-indigo-600',
  unlisted: 'bg-admin-accent-soft text-admin-muted',
  wiki:     'bg-blue-50 text-blue-600',
  notes:    'bg-amber-50 text-amber-600',
  gray:     'bg-admin-accent-soft text-admin-muted',
  indigo:   'bg-indigo-50 text-indigo-600',
  emerald:  'bg-emerald-50 text-emerald-700',
  red:      'bg-red-50 text-red-600',
  orange:   'bg-orange-50 text-orange-600',
  purple:   'bg-purple-50 text-purple-600',
  blue:     'bg-blue-50 text-blue-600',
  rose:     'bg-rose-50 text-rose-600',
  amber:    'bg-amber-50 text-amber-600',
  violet:   'bg-violet-50 text-violet-600',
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
.badge--published { background: color-mix(in srgb, var(--admin-success) 14%, transparent); color: var(--admin-success-text); }
.badge--draft     { background: color-mix(in srgb, var(--admin-warning) 14%, transparent); color: var(--admin-warning-text); }
.badge--scheduled { background: color-mix(in srgb, var(--admin-accent)  16%, transparent); color: var(--admin-accent-text);  }
.badge--warning   { background: color-mix(in srgb, var(--admin-warning) 15%, transparent); color: var(--admin-warning-text); }
/* Firewall rule verdicts (RulesTab.vue) — same token-driven treatment as
   published/draft/scheduled above, so the allow/block pill reads correctly
   in both admin themes instead of the fixed light-only `red`/`emerald`
   variants, which are deliberately non-adapting content palettes. */
.badge--allow     { background: color-mix(in srgb, var(--admin-success) 15%, transparent); color: var(--admin-success-text); }
.badge--block     { background: color-mix(in srgb, var(--admin-danger)  15%, transparent); color: var(--admin-danger-text);  }
/* Private takes a tint of the text colour; the border colour it used to sit on is the text colour in high contrast. */
.badge--private   { background: color-mix(in srgb, var(--admin-fg) 10%, transparent); color: var(--admin-fg); }
.badge-dot { width: 6px; height: 6px; border-radius: 50%; background: currentColor; flex: none; }

[data-admin-theme="dark"] .badge--published { background: color-mix(in srgb, var(--admin-success) 15%, transparent); }

/* Dark mode: the named colour variants are light pills (bg-*-50 with
   text-*-600) that stay pastel on a dark surface. Give them a translucent
   fill of their hue and its 300 shade as text, at least 5:1 on every dark
   admin surface. */
[data-admin-theme="dark"] .badge--indigo,
[data-admin-theme="dark"] .badge--pinned  { background: color-mix(in srgb, #6366f1 20%, transparent); color: #a5b4fc; }
[data-admin-theme="dark"] .badge--blue,
[data-admin-theme="dark"] .badge--wiki    { background: color-mix(in srgb, #3b82f6 20%, transparent); color: #93c5fd; }
[data-admin-theme="dark"] .badge--amber,
[data-admin-theme="dark"] .badge--notes   { background: color-mix(in srgb, #f59e0b 20%, transparent); color: #fcd34d; }
[data-admin-theme="dark"] .badge--emerald { background: color-mix(in srgb, #10b981 20%, transparent); color: #6ee7b7; }
[data-admin-theme="dark"] .badge--red     { background: color-mix(in srgb, #ef4444 20%, transparent); color: #fca5a5; }
[data-admin-theme="dark"] .badge--orange  { background: color-mix(in srgb, #f97316 20%, transparent); color: #fdba74; }
[data-admin-theme="dark"] .badge--purple  { background: color-mix(in srgb, #a855f7 20%, transparent); color: #d8b4fe; }
[data-admin-theme="dark"] .badge--rose    { background: color-mix(in srgb, #f43f5e 20%, transparent); color: #fda4af; }
[data-admin-theme="dark"] .badge--violet  { background: color-mix(in srgb, #8b5cf6 20%, transparent); color: #c4b5fd; }
</style>
