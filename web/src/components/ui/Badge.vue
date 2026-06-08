<script setup lang="ts">
import { computed } from 'vue'

const props = defineProps<{
  variant: string
  size?: 'sm' | 'xs'
  /** Render a leading status dot (used by the post-status pills). */
  dot?: boolean
}>()

// Status variants (published/draft/scheduled) use a token-driven, translucent
// treatment defined in <style> below, so they read correctly in BOTH light and
// dark — the status tokens (--admin-success/warning + --admin-accent) are
// mode-independent constants. A fixed light pill (bg-emerald-50 …) looks
// washed-out on a dark surface, which is why these three are special-cased.
const STATUS = new Set(['published', 'draft', 'scheduled'])
const isStatus = computed(() => STATUS.has(props.variant))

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
  purple:   'bg-purple-50 text-purple-600',
  blue:     'bg-blue-50 text-blue-600',
}
</script>

<template>
  <span
    class="inline-flex items-center gap-1 rounded-full font-medium align-middle"
    :class="[
      size === 'xs' ? 'px-1.5 py-0.5 text-[10px]' : 'px-2 py-0.5 text-xs',
      isStatus ? `badge--${variant}` : (variantClasses[variant] ?? 'bg-admin-accent-soft text-admin-muted'),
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
.badge-dot { width: 6px; height: 6px; border-radius: 50%; background: currentColor; flex: none; }
</style>
