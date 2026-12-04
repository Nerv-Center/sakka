<script setup lang="ts">
/**
 * Shared chrome for the themed auth pages (login / register / invitation).
 *
 * Owns everything that makes an auth page reflect the assigned theme:
 *  - the page background (`var(--bg)`, dark base when an effect is active),
 *  - the animated background effect canvas + lifecycle,
 *  - the `.auth-card` container with the theme's chosen card surface style
 *    applied via `sakka-cards` (glass / solid / sketch / rounded),
 *  - injection of the theme's design tokens (so the card's `var(--accent)`
 *    colours resolve), removed on unmount,
 *  - the shared `.auth-card` CSS vocabulary (`.field`, `.btn`, `.logo`, …).
 *
 * The page just supplies its form/content in the default slot using that
 * vocabulary. This mirrors the theme editor's FixturePreview auth mock — same
 * classes, same card-style application — so the live page matches the preview.
 */
import { ref, computed, watch, onBeforeUnmount, nextTick } from 'vue'
import { applyCardStyle } from 'sakka-cards'
import type { CardStyleId, CardInstance } from 'sakka-cards'
import { startThemeEffect, VALID_EFFECTS } from '@/composables/useThemeEffect'
import type { EffectInstance } from 'sakka-effects'
import type { AuthBgEffect } from '@/api/client'

const props = withDefaults(defineProps<{
  /** Auth card surface style id (`glass-default`, `solid-mondrian`, …). */
  cardStyle?: string
  /** Resolved design tokens: `:root{…}` plus the dark-mode rules. */
  tokens?: string
  /** Background effect config, or null for no animated background. */
  effect?: AuthBgEffect | null
}>(), {
  cardStyle: 'glass-default',
  tokens: '',
  effect: null,
})

const cardEl = ref<HTMLElement | null>(null)
const canvasEl = ref<HTMLCanvasElement | null>(null)

const hasEffect = computed(() =>
  !!props.effect && VALID_EFFECTS.includes(props.effect.effect),
)

// Readable fallback tokens so the auth page never paints as a pitch-black void
// before the themed tokens arrive (or if getLoginTheme fails and props.tokens
// stays empty). `.auth-page` falls back to `--bg` (else #0a0a0a) and the card to
// `--card-bg`, so without any tokens the page is black and the card invisible.
// The dark block is keyed on `[data-theme="dark"]` (the attribute set below) to
// match the real tokens, so the pre-fetch default already honours dark mode.
const DEFAULT_TOKENS = `:root{--bg:#fafafa;--fg:#222;--muted:#6b7280;--card-bg:#fff;--border:#e5e5e5;--accent:#2563eb;--radius:12px}
[data-theme="dark"]{--bg:#141414;--fg:#e8e8e8;--muted:#8b949e;--card-bg:#1e1e1e;--border:#30363d;--accent:#5a8dee}`

// --- Token injection: one <style> on <head>, kept in sync, removed on unmount.
// The token block uses `:root`, so it applies for the duration of the auth page
// (a full-screen, pre-auth takeover) and is torn down on navigation away.
let tokenStyle: HTMLStyleElement | null = null
function syncTokens(css: string) {
  if (!tokenStyle) {
    tokenStyle = document.createElement('style')
    tokenStyle.id = 'sakka-auth-tokens'
    document.head.appendChild(tokenStyle)
  }
  tokenStyle.textContent = css || DEFAULT_TOKENS
}
watch(() => props.tokens, syncTokens, { immediate: true })

// --- Dark mode: the auth pages are a pre-auth takeover, so there is no
// signed-in user whose preference we could read. Honour the visitor's explicit
// reader choice (`localStorage['theme']`, written by the reader's theme toggle)
// falling back to the OS `prefers-color-scheme`, and set `data-theme` on <html>
// for the duration of the takeover. That activates the theme's `[data-theme=
// "dark"]` token block, so the login is dark in dark mode instead of the
// always-light `:root`. The prior attribute is restored on unmount.
const darkQuery = typeof window !== 'undefined' && window.matchMedia
  ? window.matchMedia('(prefers-color-scheme: dark)')
  : null
let priorTheme: string | null = null
let themeSaved = false
function resolveMode(): 'dark' | 'light' {
  let stored: string | null = null
  try { stored = window.localStorage.getItem('theme') } catch { /* storage blocked (private mode / sandbox) or absent */ }
  if (stored === 'dark' || stored === 'light') return stored
  return darkQuery?.matches ? 'dark' : 'light'
}
function applyColorScheme() {
  const el = document.documentElement
  if (!themeSaved) { priorTheme = el.getAttribute('data-theme'); themeSaved = true }
  el.setAttribute('data-theme', resolveMode())
}
darkQuery?.addEventListener('change', applyColorScheme)
applyColorScheme()

// --- Card style: (re)apply to the card element, destroying any prior instance.
// Re-runs when the resolved style arrives (props update after the parent's
// async fetch) or when the card element mounts.
let cardInstance: CardInstance | null = null
function syncCardStyle() {
  cardInstance?.destroy()
  cardInstance = null
  const el = cardEl.value
  if (!el || !props.cardStyle) return
  cardInstance = applyCardStyle(props.cardStyle as CardStyleId, el)
}
watch([() => props.cardStyle, cardEl], syncCardStyle, { immediate: true })

// --- Background effect: start/stop with the resolved config.
let effectInstance: EffectInstance | null = null
async function syncEffect() {
  effectInstance?.destroy()
  effectInstance = null
  if (!hasEffect.value || !props.effect) return
  await nextTick() // ensure the canvas is in the DOM
  if (!canvasEl.value) return
  effectInstance = startThemeEffect('#sakka-auth-bg', props.effect)
}
watch([hasEffect, () => props.effect], syncEffect, { immediate: true, deep: true })

onBeforeUnmount(() => {
  tokenStyle?.remove(); tokenStyle = null
  cardInstance?.destroy(); cardInstance = null
  effectInstance?.destroy(); effectInstance = null
  darkQuery?.removeEventListener('change', applyColorScheme)
  if (themeSaved) {
    if (priorTheme === null) document.documentElement.removeAttribute('data-theme')
    else document.documentElement.setAttribute('data-theme', priorTheme)
  }
})
</script>

<template>
  <div class="auth-page" :class="{ 'auth-page--effect': hasEffect }">
    <canvas
      v-if="hasEffect"
      id="sakka-auth-bg"
      ref="canvasEl"
      class="auth-bg"
      aria-hidden="true"
    />
    <div ref="cardEl" class="auth-card">
      <slot />
    </div>
  </div>
</template>

<!--
  Non-scoped on purpose: the `.field` / `.btn` / `.logo` vocabulary must style
  slotted content from the parent pages. Every selector is `.auth-page` /
  `.auth-card`-prefixed, so nothing leaks outside an auth card.
-->
<style>
.auth-page {
  position: relative;
  min-height: 100vh;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 1rem;
  background: var(--bg, #0a0a0a);
  color: var(--fg, #fff);
  font-family: var(--font-body, 'Inter', ui-sans-serif, system-ui, sans-serif);
}
/* Dark base under the effect canvas (effects are painted on dark). */
.auth-page--effect { background: #0a0a0a; } /* theme-token-allow: always-dark auth backdrop */

.auth-bg {
  position: fixed;
  inset: 0;
  width: 100%;
  height: 100%;
  z-index: 0;
  pointer-events: none;
}

.auth-card {
  position: relative;
  z-index: 2;
  width: 380px;
  max-width: 92vw;
  padding: 2rem;
  text-align: center;
  color: var(--fg);
  /* Fallback surface — overridden by the applied card-style class (later in
     source order), but keeps the card visible if a style fails to apply. */
  background: var(--content-bg, var(--card-bg, var(--bg)));
  border: 1px solid var(--border);
  border-radius: var(--content-radius, 0);
}

/* --- Typographic bits --- */
.auth-card .logo {
  width: 56px; height: 56px; margin: 0 auto 0.75rem;
  background: var(--code-bg); border: 1px solid var(--border);
  border-radius: 12px; display: flex; align-items: center; justify-content: center;
  font-size: 1.5rem; font-weight: 500; color: var(--fg);
}
.auth-card .brand { font-size: 1.3rem; font-weight: 700; margin-bottom: 0.3rem; }
.auth-card .subtitle { font-size: 0.85rem; color: var(--muted); margin-bottom: 1.5rem; }
.auth-card .note { font-size: 0.78rem; color: var(--muted); }
.auth-card .link { font-size: 0.78rem; color: var(--accent); text-decoration: none; }
.auth-card .link:hover { text-decoration: underline; }

/* --- Form fields --- */
.auth-card .field { margin-bottom: 0.75rem; text-align: left; }
.auth-card label { display: block; font-size: 0.72rem; font-weight: 500; color: var(--muted); margin-bottom: 0.3rem; }
.auth-card input {
  width: 100%; padding: 0.6rem 0.7rem; font-size: 0.85rem;
  background: var(--code-bg); border: 1px solid var(--border);
  border-radius: 6px; color: var(--fg); outline: none;
  transition: border-color 0.15s;
}
.auth-card input:focus { border-color: var(--accent); }

/* --- Buttons --- */
.auth-card .btn {
  display: flex; align-items: center; justify-content: center; gap: 0.5rem;
  width: 100%; padding: 0.7rem; margin-top: 1rem;
  font-size: 0.88rem; font-weight: 600; border: none; border-radius: 6px;
  cursor: pointer; transition: filter 0.15s, background 0.15s;
}
.auth-card .btn:disabled { opacity: 0.55; cursor: default; }
.auth-card .btn-primary { background: var(--accent); color: #fff; }
/* Sign in text is white or black, whichever contrasts more with the accent.
   0.1791 is the accent luminance where both give 4.58:1. */
@supports (color: color(from red srgb-linear clamp(0, r * 2, 1) g b)) {
  .auth-card .btn-primary {
    color: color(from var(--accent) srgb-linear
      clamp(0, (0.1791 - (0.2126 * r + 0.7152 * g + 0.0722 * b)) * 1000000, 1)
      clamp(0, (0.1791 - (0.2126 * r + 0.7152 * g + 0.0722 * b)) * 1000000, 1)
      clamp(0, (0.1791 - (0.2126 * r + 0.7152 * g + 0.0722 * b)) * 1000000, 1)
      / 1);
  }
}
.auth-card .btn-primary:not(:disabled):hover { filter: brightness(1.08); }
.auth-card .btn-outline {
  background: transparent; border: 1px solid var(--border); color: var(--fg);
  margin-top: 0.5rem;
}
.auth-card .btn-outline:not(:disabled):hover { background: var(--code-bg); }

/* --- Divider --- */
.auth-card .divider {
  display: flex; align-items: center; gap: 0.75rem; margin: 1rem 0;
  font-size: 0.72rem; color: var(--muted);
}
.auth-card .divider::before, .auth-card .divider::after {
  content: ''; flex: 1; height: 1px; background: var(--border);
}

/* --- Inline error banner --- */
.auth-card .auth-error {
  font-size: 0.8rem; text-align: left;
  color: #dc2626; background: rgb(220 38 38 / 8%);
  border: 1px solid rgb(220 38 38 / 25%);
  border-radius: 6px; padding: 0.5rem 0.7rem; margin-bottom: 0.5rem;
}

/* --- Invitation role / permissions --- */
.auth-card .role-section {
  background: var(--code-bg); border: 1px solid var(--border);
  padding: 0.85rem; margin: 1rem 0; text-align: left; border-radius: 6px;
}
.auth-card .role-label {
  font-size: 0.62rem; text-transform: uppercase; letter-spacing: 0.08em;
  color: var(--muted); margin-bottom: 0.4rem;
}
.auth-card .role-badge {
  display: inline-block; padding: 0.12rem 0.45rem; font-size: 0.68rem; font-weight: 600;
  text-transform: uppercase; background: var(--bg); color: var(--fg);
  border: 1px solid var(--border); border-radius: 4px;
}
.auth-card .perms { list-style: none; margin: 0.65rem 0 0; padding: 0; display: grid; gap: 0.35rem; }
.auth-card .perms li { display: flex; align-items: center; gap: 0.45rem; font-size: 0.74rem; color: var(--muted); }
.auth-card .expiry { font-size: 0.7rem; color: var(--muted); margin-top: 0.75rem; }
</style>
