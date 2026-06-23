<script setup lang="ts">
/**
 * Catalog-sourced card-style picker: one live-preview tile per `[cards.*]` style
 * the active theme ships. Each tile is an iframe of the real sample-card render,
 * so you pick by seeing the actual card — and a style a theme adds appears here
 * automatically (no hardcoded list). The theme's declared default is badged;
 * picking another style overrides it, with a one-click reset back to inheriting.
 */
import { ref, computed, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { getCardStyles, getComponentConfig, type CardStyleInfo } from '@/api/client'
import { usePreviewThemeMode } from '@/composables/usePreviewThemeMode'

const props = defineProps<{
  /** The section's stored card_style. '' (or a non-catalog value) = inherit the default. */
  modelValue: string
  /** The theme whose catalog + previews to show (the home/preview theme). */
  theme: string
}>()
const emit = defineEmits<{ 'update:modelValue': [string] }>()
const { t } = useI18n()

const styles = ref<CardStyleInfo[]>([])
const themeDefault = ref('')

async function load() {
  if (!props.theme) { styles.value = []; return }
  try {
    styles.value = await getCardStyles(props.theme)
  } catch { styles.value = [] }
  // The theme's declared default (its cards component image_style), validated
  // against the catalog so the badge always points at a real tile.
  let def = ''
  try {
    def = (await getComponentConfig('cards', props.theme)).values.image_style ?? ''
  } catch { /* fall through to the first tile */ }
  themeDefault.value = styles.value.some(s => s.key === def) ? def : (styles.value[0]?.key ?? '')
}
watch(() => props.theme, load, { immediate: true })

// What is effectively selected: the override if it names a real style, else the default.
const selected = computed(() =>
  props.modelValue && styles.value.some(s => s.key === props.modelValue)
    ? props.modelValue
    : themeDefault.value,
)
const overridden = computed(() =>
  !!props.modelValue && props.modelValue !== themeDefault.value && styles.value.some(s => s.key === props.modelValue),
)

function pick(key: string) {
  // Picking the default clears the override (inherit); any other style sets it.
  emit('update:modelValue', key === themeDefault.value ? '' : key)
}
function reset() { emit('update:modelValue', '') }

function previewSrc(key: string) {
  return `/api/themes/${encodeURIComponent(props.theme)}/card-styles/${encodeURIComponent(key)}/preview`
}

// The server-rendered card preview carries no data-theme, so it defaults to the
// theme's LIGHT card — a wall of white tiles in admin dark mode. Seed each tile
// to the admin's working mode (shared with the hero/section pickers).
const root = ref<HTMLElement | null>(null)
const { onPreviewLoad: applyPreviewMode } = usePreviewThemeMode(root)

/**
 * Scale the iframe content down so the whole card fits inside the fixed-aspect
 * frame without clipping. If the card's rendered height exceeds the frame height,
 * apply a proportional scale transform and widen the iframe's logical width to
 * compensate, so it still fills horizontally.
 */
function scaleToFit(frame: HTMLIFrameElement) {
  try {
    const ch = frame.contentDocument?.documentElement.scrollHeight ?? 0
    const fh = frame.clientHeight || frame.getBoundingClientRect().height
    if (ch > fh && fh > 0) {
      const s = fh / ch
      frame.style.transformOrigin = 'top left'
      frame.style.transform = `scale(${s})`
      frame.style.width = `${100 / s}%`
      frame.style.height = `${ch}px`
    }
  } catch { /* contentDocument not ready (cross-origin or not loaded) */ }
}

function onPreviewLoad(event: Event) {
  applyPreviewMode(event)
  scaleToFit(event.target as HTMLIFrameElement)
}
</script>

<template>
  <div ref="root" class="csg" data-testid="card-style-gallery">
    <div v-if="styles.length" class="csg-cascade">
      <span>{{ t('components.cardStyleGallery.themeDefault') }}: <b>{{ themeDefault }}</b></span>
      <button v-if="overridden" type="button" class="csg-reset" data-testid="card-style-reset" @click="reset">
        {{ t('components.cardStyleGallery.resetToThemeDefault') }}
      </button>
    </div>
    <div class="csg-grid">
      <button
        v-for="s in styles"
        :key="s.key"
        type="button"
        class="csg-tile"
        :class="{ 'is-selected': s.key === selected }"
        :aria-pressed="s.key === selected"
        :data-style="s.key"
        @click="pick(s.key)"
      >
        <span class="csg-frame">
          <iframe
            class="csg-preview"
            :src="previewSrc(s.key)"
            loading="lazy"
            tabindex="-1"
            scrolling="no"
            sandbox="allow-same-origin"
            :title="t('components.cardStyleGallery.previewTitle', { key: s.key })"
            @load="onPreviewLoad"
          ></iframe>
        </span>
        <span class="csg-label">
          <span class="csg-name">{{ s.key }}</span>
          <span v-if="s.key === themeDefault" class="csg-badge">{{ t('components.cardStyleGallery.defaultBadge') }}</span>
          <span v-if="s.key === selected" class="csg-check i-carbon-checkmark"></span>
        </span>
      </button>
    </div>
    <p v-if="!styles.length" class="csg-empty">{{ t('components.cardStyleGallery.empty') }}</p>
  </div>
</template>

<style scoped>
.csg { display: flex; flex-direction: column; gap: 0.5rem; }
.csg-cascade {
  display: flex; align-items: center; gap: 0.5rem; flex-wrap: wrap;
  font-size: 0.72rem; color: var(--admin-muted);
}
.csg-cascade b { color: var(--admin-fg); text-transform: capitalize; }
.csg-reset {
  margin-left: auto; background: none; border: none; cursor: pointer; padding: 0;
  color: var(--admin-accent); font-size: 0.72rem; text-decoration: underline;
}
/* One per row: each card style renders full-width so the actual style (cover,
 * nameplate, framing) is legible — at 2 columns the cards were too small to tell
 * apart. Comparison is by scroll rather than side-by-side. */
.csg-grid { display: grid; grid-template-columns: 1fr; gap: 0.6rem; }
.csg-tile {
  display: flex; flex-direction: column; padding: 0; cursor: pointer;
  border: 2px solid var(--admin-border); border-radius: 0.55rem; background: var(--admin-surface);
  overflow: hidden; text-align: left; transition: border-color .15s, box-shadow .15s;
}
.csg-tile:hover { border-color: var(--admin-accent); }
.csg-tile.is-selected { border-color: var(--admin-accent); box-shadow: 0 0 0 1px var(--admin-accent); }
.csg-frame { display: block; aspect-ratio: 16 / 10; background: var(--admin-bg); overflow: hidden; }
.csg-preview { width: 100%; height: 100%; border: 0; pointer-events: none; display: block; }
.csg-label {
  display: flex; align-items: center; gap: 0.35rem; padding: 0.4rem 0.55rem;
  font-size: 0.74rem; font-weight: 600; border-top: 1px solid var(--admin-border); color: var(--admin-fg);
}
.csg-name { text-transform: capitalize; }
.csg-tile.is-selected .csg-label { color: var(--admin-accent); }
.csg-badge {
  font-size: 0.58rem; font-weight: 600; padding: 0.05rem 0.34rem; border-radius: 999px;
  background: var(--admin-accent-soft); color: var(--admin-accent); text-transform: uppercase; letter-spacing: .02em;
}
.csg-check { margin-left: auto; color: var(--admin-accent); }
.csg-empty { font-size: 0.72rem; color: var(--admin-muted); }
</style>
