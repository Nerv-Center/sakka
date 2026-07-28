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
// base), so a plain `bg-admin-warning/15 text-admin-warning` pairing would
// render invisible text (both resolve to the identical full-opacity
// color). color-mix() is the only way to get real translucency out of
// these tokens.
const TOKEN_DRIVEN = new Set(['published', 'draft', 'scheduled', 'warning', 'allow', 'block'])
const isTokenDriven = computed(() => TOKEN_DRIVEN.has(props.variant))

// theme-palette-file: the remaining named variants are self-contained light
// pills (bg-*-50 + text-*-NNN) — deliberate content/colour palettes, not
// adapting chrome.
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
      isTokenDriven ? `badge--${variant}` : (variantClasses[variant] ?? 'bg-admin-accent-soft text-admin-muted'),
    ]"
  >
    <span v-if="dot" class="badge-dot" />
    <slot />
  </span>
</template>

<style scoped>
.badge--published { background: color-mix(in srgb, var(--admin-success) 15%, transparent); color: var(--admin-success); }
.badge--draft     { background: color-mix(in srgb, var(--admin-warning) 18%, transparent); color: var(--admin-warning); }
.badge--scheduled { background: color-mix(in srgb, var(--admin-accent)  16%, transparent); color: var(--admin-accent);  }
.badge--warning   { background: color-mix(in srgb, var(--admin-warning) 15%, transparent); color: var(--admin-warning); }
/* Firewall rule verdicts (RulesTab.vue) — same token-driven treatment as
   published/draft/scheduled above, so the allow/block pill reads correctly
   in both admin themes instead of the fixed light-only `red`/`emerald`
   variants, which are deliberately non-adapting content palettes. */
.badge--allow     { background: color-mix(in srgb, var(--admin-success) 15%, transparent); color: var(--admin-success); }
.badge--block     { background: color-mix(in srgb, var(--admin-danger)  15%, transparent); color: var(--admin-danger);  }
.badge-dot { width: 6px; height: 6px; border-radius: 50%; background: currentColor; flex: none; }
</style>
