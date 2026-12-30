<script setup lang="ts">
/**
 * Card-style picker: a compact sidebar trigger + a full-screen modal.
 *
 * The old in-sidebar gallery rendered every style at full card height — five
 * 150-500px tiles of wildly different sizes made the panel enormous, ragged,
 * and unscalable as themes add styles. Instead the sidebar keeps a select-like
 * trigger showing the effective pick (live mini preview + name + inherit/override
 * hint); clicking it opens an EditorDialog(size=full): a uniform style list on
 * the left, the real full-size card render as the stage. Selection is instant
 * and the trigger stays in sync.
 *
 * All previews are the same live iframe render (`/card-styles/<key>/preview`,
 * admin dark/light synced). Minis render the card at a fixed width and hard-
 * scale it (cover-crop) into a uniform box; the stage shows the card whole,
 * only scaling DOWN when it would overflow the viewport. Cover images and
 * aspect-ratio cards settle their height after the iframe's load event, so
 * every fit re-measures via ResizeObserver — the lesson of the old gallery's
 * overflow bug.
 */
import { ref, computed, watch, onUnmounted } from 'vue'
import { useI18n } from 'vue-i18n'
import { getCardStyles, getComponentConfig, type CardStyleInfo } from '@/api/client'
import { usePreviewThemeMode } from '@/composables/usePreviewThemeMode'
import EditorDialog from './ui/EditorDialog.vue'
import EmptyState from '@/components/ui/EmptyState.vue'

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
const open = ref(false)

watch(() => props.theme, async (theme, _previous, onCleanup) => {
  let stale = false
  onCleanup(() => { stale = true })
  styles.value = []
  themeDefault.value = ''
  if (!theme) return
  try {
    const catalog = await getCardStyles(theme)
    if (stale) return
    styles.value = catalog
  } catch { return }
  // The theme's declared default (its cards component image_style), validated
  // against the catalog so the badge always points at a real entry.
  let def = ''
  try {
    def = (await getComponentConfig('cards', theme)).values.image_style ?? ''
  } catch { /* fall through to the first style */ }
  if (stale) return
  themeDefault.value = styles.value.some(s => s.key === def) ? def : (styles.value[0]?.key ?? '')
}, { immediate: true })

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

// The server-rendered previews carry no data-theme, so they default to the
// theme's LIGHT card. Seed each frame to the admin's working mode. Two roots
// because the modal teleports out of the trigger's subtree.
const triggerRoot = ref<HTMLElement | null>(null)
const modalRoot = ref<HTMLElement | null>(null)
const { onPreviewLoad: applyTriggerMode } = usePreviewThemeMode(triggerRoot)
const { onPreviewLoad: applyModalMode } = usePreviewThemeMode(modalRoot)

// ---- iframe fitting ----------------------------------------------------
/** Width minis render the card at before being scaled into their box. */
const MINI_RENDER_W = 240

function neutralizeWrapper(doc: Document) {
  // Zero the preview page's body padding + grid margin so only the card shows.
  if (doc.getElementById('csp-fit')) return
  const s = doc.createElement('style')
  s.id = 'csp-fit'
  s.textContent = 'body{padding:0!important;margin:0!important}.space-grid{margin:0!important;padding:0!important;gap:0!important}'
  doc.head.appendChild(s)
}

const triggerObservers: ResizeObserver[] = []
const modalObservers: ResizeObserver[] = []
function observeCard(card: HTMLElement, bucket: ResizeObserver[], fit: () => void) {
  fit()
  try {
    const ro = new ResizeObserver(fit)
    ro.observe(card)
    bucket.push(ro)
  } catch { /* ResizeObserver unavailable — the initial fit stands */ }
}

/** Cover-crop a mini preview into its fixed square box. */
function fitMini(event: Event, bucket: ResizeObserver[]) {
  const iframe = event.target as HTMLIFrameElement
  const doc = iframe.contentDocument
  if (!doc) return
  neutralizeWrapper(doc)
  const card = doc.querySelector<HTMLElement>('[class*="space-card"]')
  const box = iframe.parentElement
  if (!card || !box) return
  observeCard(card, bucket, () => {
    const h = Math.max(1, Math.ceil(card.getBoundingClientRect().height))
    iframe.style.height = `${h}px`
    const b = box.clientWidth || 40
    const scale = Math.max(b / MINI_RENDER_W, b / h)
    iframe.style.transform = `translate(-50%, -50%) scale(${scale})`
  })
}
function onTriggerMiniLoad(event: Event) {
  applyTriggerMode(event)
  fitMini(event, triggerObservers)
}
function onListMiniLoad(event: Event) {
  applyModalMode(event)
  fitMini(event, modalObservers)
}

// Stage: ALL styles' frames mount once per modal open, stacked in the same
// grid cell; picking a style only toggles visibility — no iframe teardown, no
// refetch, so switching is instant (a :key="selected" swap used to destroy and
// refetch the stage on every click, ~100ms+ each on a debug backend). Hidden
// shells keep layout (visibility, not display), so they stay measurable and
// their fits track cover/aspect settling while hidden. Each card renders whole
// at the shell's width and scales DOWN (never up) when taller than the stage
// (a floor keeps tiny screens usable — then the stage scrolls).
const stageEl = ref<HTMLElement | null>(null)
const stageLoaded = ref(new Set<string>())
const stageFits = new Map<string, () => void>()
function onStageLoad(event: Event) {
  const iframe = event.target as HTMLIFrameElement
  const key = iframe.dataset.styleKey ?? ''
  // Mark loaded first: the spinner must clear even if the doc is unreadable.
  stageLoaded.value = new Set(stageLoaded.value).add(key)
  applyModalMode(event)
  const doc = iframe.contentDocument
  if (!doc) return
  neutralizeWrapper(doc)
  const card = doc.querySelector<HTMLElement>('[class*="space-card"]')
  if (!card) return
  const fit = () => {
    const stage = stageEl.value
    const shell = iframe.parentElement
    if (!stage || !shell) return
    const h = Math.max(1, Math.ceil(card.getBoundingClientRect().height))
    iframe.style.height = `${h}px`
    const avail = stage.clientHeight - 56
    const scale = Math.max(0.6, Math.min(1, avail / h))
    iframe.style.transform = `scale(${scale})`
    shell.style.height = `${Math.ceil(h * scale)}px`
  }
  stageFits.set(key, fit)
  observeCard(card, modalObservers, fit)
}

// Re-fit every stage frame when the stage box resizes (window resize, reflow).
let stageRo: ResizeObserver | null = null
watch(stageEl, el => {
  stageRo?.disconnect()
  stageRo = null
  if (!el) return
  try {
    stageRo = new ResizeObserver(() => stageFits.forEach(fit => fit()))
    stageRo.observe(el)
  } catch { /* initial fits stand */ }
})

watch(open, isOpen => {
  if (isOpen) return
  modalObservers.forEach(o => o.disconnect())
  modalObservers.length = 0
  stageFits.clear()
  stageLoaded.value = new Set()
})
onUnmounted(() => {
  triggerObservers.forEach(o => o.disconnect())
  modalObservers.forEach(o => o.disconnect())
  stageRo?.disconnect()
})
</script>

<template>
  <div ref="triggerRoot" class="csp" data-testid="card-style-picker">
    <button
      v-if="styles.length"
      type="button"
      class="csp-trigger"
      data-testid="card-style-trigger"
      @click="open = true"
    >
      <span class="csp-mini">
        <iframe
          v-if="selected"
          :key="selected"
          class="csp-mini-frame"
          :src="previewSrc(selected)"
          loading="lazy"
          tabindex="-1"
          scrolling="no"
          sandbox="allow-same-origin"
          :title="t('components.cardStylePicker.previewTitle', { key: selected })"
          @load="onTriggerMiniLoad"
        ></iframe>
      </span>
      <span class="csp-trigger-txt">
        <span class="csp-name">{{ selected }}</span>
        <span class="csp-hint">{{ overridden ? t('components.cardStylePicker.override') : t('components.cardStylePicker.themeDefault') }}</span>
      </span>
      <span class="csp-chev i-carbon-chevron-right"></span>
    </button>
    <EmptyState v-else compact>{{ t('components.cardStylePicker.empty') }}</EmptyState>

    <EditorDialog
      v-if="open"
      :title="t('components.cardStylePicker.title')"
      size="full"
      flush-body
      @close="open = false"
    >
      <template #header>
        <div class="csp-cascade">
          <span>{{ t('components.cardStylePicker.themeDefault') }}: <b>{{ themeDefault }}</b></span>
          <button
            v-if="overridden"
            type="button"
            class="csp-reset"
            data-testid="card-style-reset"
            @click="reset"
          >
            {{ t('components.cardStylePicker.resetToThemeDefault') }}
          </button>
        </div>
      </template>

      <div ref="modalRoot" class="csp-body" data-testid="card-style-modal">
        <div class="csp-list">
          <button
            v-for="s in styles"
            :key="s.key"
            type="button"
            class="csp-item"
            :class="{ 'is-selected': s.key === selected }"
            :aria-pressed="s.key === selected"
            :data-style="s.key"
            @click="pick(s.key)"
          >
            <span class="csp-mini">
              <iframe
                class="csp-mini-frame"
                :src="previewSrc(s.key)"
                loading="lazy"
                tabindex="-1"
                scrolling="no"
                sandbox="allow-same-origin"
                :title="t('components.cardStylePicker.previewTitle', { key: s.key })"
                @load="onListMiniLoad"
              ></iframe>
            </span>
            <span class="csp-item-txt">
              <span class="csp-name">{{ s.key }}</span>
              <span v-if="s.key === themeDefault" class="csp-badge">{{ t('components.cardStylePicker.defaultBadge') }}</span>
            </span>
            <span v-if="s.key === selected" class="csp-check i-carbon-checkmark"></span>
          </button>
        </div>
        <div ref="stageEl" class="csp-stage">
          <div
            v-for="s in styles"
            :key="s.key"
            class="csp-shell"
            :class="{ 'is-active': s.key === selected }"
          >
            <iframe
              class="csp-stage-frame"
              :src="previewSrc(s.key)"
              :data-style-key="s.key"
              tabindex="-1"
              scrolling="no"
              sandbox="allow-same-origin"
              :title="t('components.cardStylePicker.previewTitle', { key: s.key })"
              @load="onStageLoad"
            ></iframe>
          </div>
          <div v-if="!stageLoaded.has(selected)" class="csp-stage-loading" aria-hidden="true">
            <span class="csp-spinner"></span>
          </div>
        </div>
      </div>
    </EditorDialog>
  </div>
</template>

<style scoped>
/* ---- trigger (in the sidebar field panel) ---- */
.csp-trigger {
  display: flex; align-items: center; gap: 0.6rem; width: 100%;
  background: var(--admin-bg); border: 1px solid var(--admin-border); border-radius: 8px;
  padding: 0.5rem 0.6rem; cursor: pointer; color: var(--admin-fg); font: inherit; text-align: left;
  transition: border-color 0.15s;
}
.csp-trigger:hover { border-color: var(--admin-accent); }
.csp-trigger-txt { display: flex; flex-direction: column; gap: 0.1rem; min-width: 0; }
.csp-name { font-size: 0.8rem; font-weight: 600; text-transform: capitalize; }
.csp-hint { font-size: 0.62rem; color: var(--admin-muted); }
.csp-chev { margin-left: auto; color: var(--admin-muted); flex: none; }

/* ---- mini previews (trigger + list rows): uniform cover-cropped boxes ---- */
.csp-mini {
  width: 2.5rem; height: 2.5rem; border-radius: 6px; overflow: hidden; position: relative;
  background: var(--admin-bg); border: 1px solid var(--admin-border); flex: none;
}
.csp-mini-frame {
  position: absolute; top: 50%; left: 50%;
  width: 240px; /* MINI_RENDER_W: card render width before scaling */
  height: 150px;
  border: 0; pointer-events: none; transform-origin: center;
}

/* ---- modal header cascade ---- */
.csp-cascade {
  display: flex; align-items: center; gap: 0.75rem;
  font-size: 0.72rem; color: var(--admin-muted);
}
.csp-cascade b { color: var(--admin-fg); text-transform: capitalize; }
.csp-reset {
  background: none; border: none; cursor: pointer; padding: 0;
  color: var(--admin-accent); font-size: 0.72rem; text-decoration: underline; font-family: inherit;
}

/* ---- modal body: list + stage ---- */
.csp-body { flex: 1; display: flex; min-height: 0; }
.csp-list {
  width: 15.5rem; flex: none; border-right: 1px solid var(--admin-border);
  overflow-y: auto; padding: 0.6rem; display: flex; flex-direction: column; gap: 0.35rem;
}
.csp-item {
  display: flex; align-items: center; gap: 0.6rem; width: 100%; padding: 0.4rem 0.5rem;
  background: none; border: 2px solid transparent; border-radius: 8px; cursor: pointer;
  color: var(--admin-fg); font: inherit; text-align: left;
  transition: background 0.12s, border-color 0.12s;
}
.csp-item:hover { background: var(--admin-accent-soft); }
.csp-item.is-selected { border-color: var(--admin-accent); background: var(--admin-accent-soft); }
.csp-item-txt { display: flex; flex-direction: column; gap: 0.15rem; min-width: 0; }
.csp-item .csp-name { font-size: 0.78rem; }
.csp-badge {
  align-self: flex-start;
  font-size: 0.58rem; font-weight: 600; padding: 0.05rem 0.34rem; border-radius: 999px;
  background: var(--admin-accent-soft); color: var(--admin-accent-text); text-transform: uppercase; letter-spacing: 0.02em;
}
.csp-check { margin-left: auto; color: var(--admin-accent); flex: none; }

.csp-stage {
  flex: 1; min-width: 0; display: grid; place-items: center;
  overflow: auto; background: var(--admin-bg); padding: 1.75rem;
}
/* All shells stack in the same grid cell; only the active one is visible.
 * visibility (not display) keeps hidden shells laid out and measurable. */
.csp-shell { grid-area: 1 / 1; width: min(560px, 100%); visibility: hidden; }
.csp-shell.is-active { visibility: visible; }
.csp-stage-frame {
  display: block; width: 100%; height: 150px; border: 0; pointer-events: none;
  transform-origin: top center;
}
.csp-stage-loading { grid-area: 1 / 1; display: flex; }
.csp-spinner {
  width: 1.6rem; height: 1.6rem; border-radius: 50%;
  border: 2px solid var(--admin-border); border-top-color: var(--admin-accent);
  animation: csp-spin 0.7s linear infinite;
}
@keyframes csp-spin { to { transform: rotate(360deg); } }

/* Narrow viewports: stack the list above the stage. */
@media (max-width: 700px) {
  .csp-body { flex-direction: column; }
  .csp-list { width: 100%; flex-direction: row; overflow-x: auto; overflow-y: hidden;
    border-right: 0; border-bottom: 1px solid var(--admin-border); }
  .csp-item { width: auto; flex: none; }
}
</style>
