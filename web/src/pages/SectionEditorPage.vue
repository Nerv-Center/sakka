<script setup lang="ts">
import { ref, computed, watch, onBeforeUnmount } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { getSection, putSection, sectionPreview, POST_SOURCES } from '@/api/client'
import type { SectionSpec, SectionSlot } from '@/api/client'
import { usePageLoad } from '@/composables/usePageLoad'
import { useSaveState } from '@/composables/useSaveState'
import { toErrorMessage } from '@/utils/error'
import CardStructureEditor from '@/components/cards/CardStructureEditor.vue'
import CardCssEditor from '@/components/cards/CardCssEditor.vue'
import CardEffects from '@/components/cards/CardEffects.vue'
import { regionBadge } from '@/components/cards/cardFriendly'
import { rekeySectionCss } from '@/components/cards/dimensionsCss'
import UiEditor from '@/components/ui/UiEditor.vue'
import type { UiEditorGroup } from '@/components/ui/UiEditor.vue'
import EditorToolbarNav from '@/components/ui/EditorToolbarNav.vue'

// The post-section style editor — the section analogue of CardEditorPage. It
// reuses the same editing pieces (UiEditor shell, the parameterized
// CardStructureEditor/CardEffects with POST_SOURCES, the source-agnostic
// CardCssEditor) and the same load/save/preview machinery.
//
// Two differences from the card editor:
//   1. No Size panel. A section has no aspect ratio; arrangement is pure CSS, so
//      there is no managed dimensions block — `userCss` IS the saved CSS. There
//      is no compose/split round-trip; what you type is what is stored.
//   2. The CSS hook is `.section--<key>` (not `.space-card--<key>`), so the
//      duplicate flow rekeys with rekeySectionCss.

const route = useRoute()
const router = useRouter()

// Reactive route identity — derived from the live route, NOT captured once.
// Vue Router reuses this component across a same-route param change (saving a
// new style replaces the `new` key with the saved one); reading these once in
// setup would leave the editor stuck in "create" mode until a hard reload.
const slug = computed(() => route.params.slug as string)
const keyParam = computed(() => route.params.key as string)
const fromQuery = computed(() => route.query.from as string | undefined)

// Whether this is a create flow vs an existing-section edit.
const isNew = computed(() => keyParam.value === 'new')

// --- Editor panel groups (the section editor's rail) — no Size panel ---
const GROUPS: UiEditorGroup[] = [
  { key: 'structure', label: 'Structure', icon: 'i-carbon-list-boxes' },
  { key: 'style', label: 'Style', icon: 'i-carbon-code' },
  { key: 'effects', label: 'Effects', icon: 'i-carbon-magic-wand-filled' },
]
const activeGroup = ref('structure')

// The Style panel uses a wide editor-beside-preview split, so its config goes in
// the preview area, not the narrow side rail. Suppress the side panel there.
const styleActive = computed(() => activeGroup.value === 'style')

// --- State ---
const loadError = ref('')
// Editable key (only in create flows)
const newKey = ref('')
const spec = ref<SectionSpec>({ style: '', slots: [{ region: 'title', source: 'title' } as SectionSlot] })
// The user's hand-written CSS. For sections this is the WHOLE stored CSS — there
// is no managed dimensions block to keep separate (see the file header).
const userCss = ref('')
// The currently selected structure zone (drives the inline config + the
// labelled overlay highlighting the matching region on the preview).
const selectedZone = ref<number | null>(null)
// Save baseline (slots + css), serialized — drives dirty tracking + Reset.
const baseline = ref('')

const { saving, saveStatus, error: saveError, save: doSave } = useSaveState()

// The key actually used for API calls and preview URLs.
const effectiveKey = computed(() =>
  isNew.value ? newKey.value.trim() : keyParam.value,
)

// Built-in slug detection — the API returns 403 on write; surface proactively too.
const BUILTIN_SLUG = 'vanilla-base'
const isBuiltin = computed(() => slug.value === BUILTIN_SLUG)

// ── Live preview ──────────────────────────────────────────────────────────
// `keyedTo` tracks the key the hand-written CSS selectors currently target: the
// edited section's own key, the SOURCE key on a fresh duplicate (its loaded CSS
// targets `.section--<from>`), or the temp `preview` key for a blank section.
// The preview renders under the typed key, falling back to `keyedTo` — so a
// duplicate previews STYLED immediately (CSS + preview agree on the source key)
// before any key is typed, and a blank section previews under `preview`.
const keyedTo = ref('preview')
const previewKey = computed(() => effectiveKey.value || keyedTo.value)
// For the preview, target the CSS at whichever key the preview renders under.
const previewCss = computed(() => rekeySectionCss(userCss.value, keyedTo.value, previewKey.value))
// The rendered preview page (server HTML), bound to the iframe via `srcdoc`.
const previewHtml = ref('')
const previewError = ref('')

// The preview frame auto-sizes to the rendered section so it never scrolls. A
// section's height varies with its content/columns, so a fixed frame would clip
// or scroll. The srcdoc is same-origin, so we read its content height on load
// (and once more after layout settles).
const previewHeight = ref(420)
function onPreviewLoad(e: Event) {
  const iframe = e.target as HTMLIFrameElement | null
  const measure = () => {
    try {
      const body = iframe?.contentDocument?.body
      if (!body) return
      // Measure the BODY, not documentElement: the root element's scrollHeight is
      // clamped to at least the iframe's own viewport height, so sizing the frame
      // from it ratchets — the frame could grow but never shrink. The body is
      // auto-height, so it reports the true content height in both directions.
      const h = body.scrollHeight
      if (h > 0) previewHeight.value = Math.min(700, Math.max(180, h + 8))
    } catch { /* cross-origin — never for srcdoc, but stay safe */ }
  }
  // Layout settles in stages: measure on load, next frame, and once more after a
  // beat to catch the final height.
  measure()
  requestAnimationFrame(measure)
  setTimeout(measure, 150)
}

// When a real key is typed (or changed), rewrite the CSS selectors from the key
// they currently target to the new one, so the rules keep matching the section
// the preview renders. Only fires for a non-empty key — a blank section keeps
// the `preview` fallback until the author commits to a key.
watch(effectiveKey, (next) => {
  if (next && next !== keyedTo.value) {
    userCss.value = rekeySectionCss(userCss.value, keyedTo.value, next)
    keyedTo.value = next
  }
})

// Debounced live render: POST the in-progress {key, spec, css} ~250ms after the
// last change and show the returned page. A brand-new section previews too.
let previewTimer: ReturnType<typeof setTimeout> | undefined
async function renderPreview() {
  const key = previewKey.value
  try {
    const html = await sectionPreview(slug.value, key, {
      spec: { ...spec.value, style: key, slots: spec.value.slots },
      css: previewCss.value,
    })
    previewHtml.value = html
    previewError.value = ''
  } catch (e) {
    previewError.value = e instanceof Error ? e.message : 'Preview failed'
  }
}
function schedulePreview() {
  if (previewTimer) clearTimeout(previewTimer)
  previewTimer = setTimeout(renderPreview, 250)
}

// Re-render whenever the structure, CSS, or key changes.
watch(
  () => [JSON.stringify(spec.value.slots), previewCss.value, previewKey.value],
  schedulePreview,
)
onBeforeUnmount(() => { if (previewTimer) clearTimeout(previewTimer) })

// Key validation: [A-Za-z0-9_-], 1–64 chars
function validateKey(k: string): string | null {
  if (!k) return 'Key is required.'
  if (!/^[A-Za-z0-9_-]{1,64}$/.test(k)) return 'Key must be 1–64 characters: letters, digits, underscore, or hyphen.'
  return null
}

const keyError = computed(() => isNew.value ? validateKey(newKey.value.trim()) : null)

// Serialized snapshot of the persistable section content (slots + css). For
// sections the stored css IS userCss, keyed to the section's own key, so the
// snapshot keys it to the effective key for a stable comparison across the
// blank-card `preview` fallback.
const snapshotCss = computed(() =>
  rekeySectionCss(userCss.value, keyedTo.value, effectiveKey.value || keyedTo.value),
)
const snapshot = computed(() => JSON.stringify({ slots: spec.value.slots, css: snapshotCss.value }))

const isDirty = computed(() => {
  if (isBuiltin.value) return false
  // A new section is saveable as soon as it has a valid key (even a bare
  // duplicate); once saved, isNew flips to false and dirty tracks edits.
  if (isNew.value) return !keyError.value
  return snapshot.value !== baseline.value
})

// --- Load (factored so a route-param change can re-run it) ---
async function loadSection() {
  let loadedCss = ''
  // The key the loaded CSS selectors target: the edited section's own key, or
  // the source section's key on a duplicate. A blank new section loads no CSS,
  // so its selectors start at the temp `preview` key the editor previews under.
  let sourceKey = 'preview'
  if (!isNew.value) {
    const payload = await getSection(slug.value, keyParam.value)
    spec.value = { ...payload.spec }
    loadedCss = payload.css
    sourceKey = keyParam.value
  } else if (fromQuery.value) {
    const payload = await getSection(slug.value, fromQuery.value)
    spec.value = { ...payload.spec }
    loadedCss = payload.css
    sourceKey = fromQuery.value
  } else {
    // A blank new section (no ?from): reset to the single default title slot, so
    // a navigation in from another section doesn't carry its structure over.
    spec.value = { style: '', slots: [{ region: 'title', source: 'title' } as SectionSlot] }
  }
  // The stored css is the hand-written css as-is (no managed block to split).
  userCss.value = loadedCss.replace(/\s+$/, '')
  // The loaded selectors target the source key as-is — DON'T rewrite them here.
  // A fresh duplicate keeps targeting `.section--<from>` and previews under that
  // same key (styled immediately); the rekey happens only once the author
  // commits to a new key. Edit mode's source key IS the section's key.
  keyedTo.value = sourceKey
  selectedZone.value = null
  baseline.value = snapshot.value
  // Kick off the live render (the change-watchers fire only on subsequent edits).
  renderPreview()
}

const { loading } = usePageLoad(loadSection, loadError)

// Vue Router REUSES this component across a same-route param change, so going
// from …/sections/a to …/sections/b would otherwise keep section `a`'s state
// under `b`'s key. Reload on a genuine key change — but skip the save-driven
// new→saved-key transition: there the editor is committing in place (the data is
// already correct), and reloading would refetch + flash. `savedKey` is set by
// save() just before it navigates.
let savedKey = ''
watch(keyParam, async (next, prev) => {
  if (next === prev || next === savedKey) {
    savedKey = ''
    return
  }
  newKey.value = ''
  try {
    await loadSection()
  } catch (e) {
    loadError.value = toErrorMessage(e, 'Failed to load section')
  }
})

// --- Save ---
function save() {
  if (isBuiltin.value) return
  if (isNew.value) {
    const err = validateKey(newKey.value.trim())
    if (err) {
      saveError.value = err
      return
    }
  }
  doSave(async () => {
    const k = effectiveKey.value
    // The stored CSS targets the section's own key. In edit mode keyedTo already
    // equals k; on a fresh duplicate the watch on effectiveKey has rekeyed
    // userCss to k by the time a valid key is typed, so userCss is correct here.
    const css = rekeySectionCss(userCss.value, keyedTo.value, k)
    const body = {
      spec: { ...spec.value, style: k, slots: spec.value.slots },
      css,
    }
    await putSection(slug.value, k, body)
    userCss.value = css
    keyedTo.value = k
    baseline.value = snapshot.value
    if (isNew.value) {
      savedKey = k
      await router.replace(`/admin/themes/${slug.value}/sections/${encodeURIComponent(k)}`)
    }
  })
}

// Reset reverts unsaved edits (slots + css back to the baseline).
function reset() {
  const base = JSON.parse(baseline.value) as { slots: SectionSlot[]; css: string }
  spec.value = { ...spec.value, slots: base.slots }
  // The baseline css is keyed to the effective key; re-target it to whatever the
  // editor currently previews under so the live preview stays styled.
  userCss.value = rekeySectionCss(base.css, effectiveKey.value || keyedTo.value, keyedTo.value)
  selectedZone.value = null
}

function refreshPreview() {
  renderPreview()
}

function updateSlots(s: SectionSlot[]) {
  spec.value = { ...spec.value, slots: s }
}
</script>

<template>
  <!-- Loading -->
  <template v-if="loading">
    <div class="px-8 py-5 bg-admin-surface border-b border-admin-border shrink-0">
      <h1 class="text-xl font-semibold text-admin-fg">Loading...</h1>
    </div>
    <div class="flex-1 flex items-center justify-center">
      <span class="text-sm text-admin-muted">Loading section...</span>
    </div>
  </template>

  <template v-else>
    <!-- Built-in (read-only) banner -->
    <div v-if="isBuiltin" class="px-6 py-2 bg-amber-50 text-amber-700 text-sm border-b border-amber-200 flex items-center gap-2 shrink-0">
      <div class="i-carbon-information text-base"></div>
      Built-in theme is read-only — duplicate it to a custom theme to edit.
    </div>

    <!-- Load error -->
    <div v-if="loadError" class="px-6 py-2 bg-red-50 text-red-700 text-sm border-b border-red-200 flex items-center gap-2 shrink-0">
      {{ loadError }}
      <button class="ml-auto text-red-400 hover:text-red-600 bg-transparent border-none cursor-pointer text-xs" @click="loadError = ''">dismiss</button>
    </div>

    <!-- Save error -->
    <div v-if="saveError" class="px-6 py-2 bg-red-50 text-red-700 text-sm border-b border-red-200 flex items-center gap-2 shrink-0">
      {{ saveError }}
      <button class="ml-auto text-red-400 hover:text-red-600 bg-transparent border-none cursor-pointer text-xs" @click="saveError = ''">dismiss</button>
    </div>

    <UiEditor
      :groups="GROUPS"
      v-model:activeGroup="activeGroup"
      :read-only="isBuiltin"
      :is-dirty="isDirty"
      :saving="saving"
      :save-status="saveStatus"
      :hide-config="styleActive"
      hide-filter
      @save="save"
      @reset="reset"
      @refresh-preview="refreshPreview"
    >
      <!-- Toolbar: back to the theme + a breadcrumb scoped to this section -->
      <template #toolbar-start>
        <EditorToolbarNav
          :back-label="slug"
          :back-to="`/admin/themes/${slug}`"
          title=""
          :badge="isBuiltin ? 'Built-in' : undefined"
          :badge-icon="isBuiltin ? 'i-carbon-locked' : undefined"
        >
          <div class="w-px h-5 bg-admin-border mx-1.5"></div>
        </EditorToolbarNav>

        <nav class="flex items-center gap-1.5 text-xs text-admin-muted">
          <span>Sections</span>
          <span class="text-admin-border">/</span>
          <template v-if="isNew">
            <input
              v-model="newKey"
              data-testid="section-key"
              type="text"
              aria-label="Section key"
              class="w-44 px-2 py-1 text-xs font-mono rounded-md border-none ring-1 ring-admin-border bg-admin-surface text-admin-fg outline-none focus:ring-admin-accent"
              placeholder="my-section"
              autocomplete="off"
              spellcheck="false"
            >
          </template>
          <span v-else class="font-mono text-admin-fg font-medium">{{ keyParam }}</span>
        </nav>

        <span v-if="isNew && newKey.trim() && keyError" class="text-xs text-red-600">{{ keyError }}</span>
      </template>

      <!-- Config: Structure / Effects (Style lives in the wide split below) -->
      <template #config>
        <!-- Structure: visual zone stack, offering the post-field allowlist -->
        <template v-if="activeGroup === 'structure'">
          <CardStructureEditor
            :slots="spec.slots"
            :selected="selectedZone"
            :sources="POST_SOURCES"
            @update:slots="updateSlots"
            @update:selected="v => { selectedZone = v }"
          />
          <div class="anno">
            <div class="i-carbon-information text-base text-admin-accent shrink-0 mt-px"></div>
            <span>
              Each zone surfaces one <b>post field</b> — the source stays the
              safety gate (a section can only show fields Sakka ships), but you
              pick from plain-language options, not raw field names.
            </span>
          </div>
        </template>

        <!-- Effects: pick-and-see gallery applied per zone -->
        <template v-else-if="activeGroup === 'effects'">
          <CardEffects
            :slots="spec.slots"
            :sources="POST_SOURCES"
            @update:slots="updateSlots"
          />
        </template>
      </template>

      <!-- Preview: section render (+ Style split when style is active) -->
      <template #preview>
        <!-- STYLE: editor beside the preview, full height, ~half each -->
        <div v-if="styleActive" class="style-split">
          <div class="style-cm">
            <CardCssEditor
              :model-value="userCss"
              :style-key="effectiveKey || undefined"
              selector-prefix=".section--"
              :on-save="save"
              @update:model-value="v => { userCss = v }"
            />
          </div>
          <div class="style-prev preview-canvas">
            <div class="section-frame" :style="{ height: previewHeight + 'px' }">
              <!-- theme-token-allow: section renders on a literal white canvas -->
              <!-- allow-same-origin so the page's CSP `'self'` font URLs resolve; the CSP
                   (default-src 'none', no script-src) blocks scripts regardless. -->
              <iframe :srcdoc="previewHtml" sandbox="allow-same-origin" scrolling="no" title="Section preview" class="section-iframe" @load="onPreviewLoad"></iframe>
              <div v-if="!previewHtml" class="section-placeholder">{{ previewError || 'Rendering preview…' }}</div>
            </div>
            <div class="prev-note prev-note--live"><span class="live-dot"></span>live preview</div>
          </div>
        </div>

        <!-- STRUCTURE / EFFECTS: section render, checkerboard canvas -->
        <div v-else class="preview-canvas">
          <div class="section-frame" :style="{ height: previewHeight + 'px' }">
            <!-- theme-token-allow: section renders on a literal white canvas -->
            <!-- allow-same-origin so the page's CSP `'self'` font URLs resolve; the CSP
                 (default-src 'none', no script-src) blocks scripts regardless. -->
            <iframe :srcdoc="previewHtml" sandbox="allow-same-origin" scrolling="no" title="Section preview" class="section-iframe" @load="onPreviewLoad"></iframe>
            <div v-if="!previewHtml" class="section-placeholder">{{ previewError || 'Rendering preview…' }}</div>
            <!-- Region overlay: labels the selected zone's region on the preview -->
            <div
              v-if="previewHtml && activeGroup === 'structure' && selectedZone !== null && spec.slots[selectedZone]"
              class="region-overlay"
            >
              <span class="region-label">{{ regionBadge(spec.slots[selectedZone]!.region) }}</span>
            </div>
          </div>
          <div class="prev-note"><span class="live-dot"></span>live — the section as a visitor sees it</div>
        </div>
      </template>
    </UiEditor>
  </template>
</template>

<style scoped>
/* Inline annotation note used under the Structure panel. */
.anno {
  display: flex;
  gap: 0.55rem;
  align-items: flex-start;
  margin-top: 0.85rem;
  padding: 0.65rem 0.75rem;
  background: var(--admin-surface);
  border: 1px solid var(--admin-border);
  border-left: 3px solid var(--admin-accent);
  border-radius: 8px;
  font-size: 12px;
  color: var(--admin-muted);
  line-height: 1.45;
}
.anno b {
  color: var(--admin-fg);
  font-weight: 650;
}

/* ── Preview canvas: checkerboard, with the section spanning the pane width ── */
.preview-canvas {
  flex: 1;
  display: flex;
  flex-direction: column;
  align-items: stretch;
  justify-content: flex-start;
  min-width: 0;
  position: relative;
  padding: 1.5rem;
  overflow: auto;
  background-color: var(--admin-bg);
  background-image:
    linear-gradient(45deg, color-mix(in srgb, var(--admin-border) 40%, transparent) 25%, transparent 25%),
    linear-gradient(-45deg, color-mix(in srgb, var(--admin-border) 40%, transparent) 25%, transparent 25%),
    linear-gradient(45deg, transparent 75%, color-mix(in srgb, var(--admin-border) 40%, transparent) 75%),
    linear-gradient(-45deg, transparent 75%, color-mix(in srgb, var(--admin-border) 40%, transparent) 75%);
  background-size: 16px 16px;
  background-position: 0 0, 0 8px, 8px -8px, -8px 0;
}
/* Unlike a card (a fixed ~360px tile), a section spans the content width — its
   arrangement IS the design — so the frame fills the pane. */
.section-frame {
  position: relative;
  width: 100%;
  max-width: 980px;
  margin: 0 auto;
  min-height: 180px;
  transition: height 0.12s ease;
  border-radius: 10px;
  box-shadow: 0 2px 12px rgba(16, 18, 29, 0.16);
  background: #fff;
  overflow: hidden;
}
.section-iframe {
  width: 100%;
  height: 100%;
  border: none;
  border-radius: 10px;
  background: #fff;
}
.section-placeholder {
  width: 100%;
  height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 0 1.5rem;
  text-align: center;
  font-size: 0.8rem;
  color: var(--admin-muted);
  border: 1px dashed var(--admin-border);
  border-radius: 10px;
}
.prev-note {
  position: absolute;
  bottom: 8px;
  left: 50%;
  transform: translateX(-50%);
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: 10.5px;
  color: var(--admin-muted);
  background: var(--admin-surface);
  padding: 2px 8px;
  border-radius: 999px;
  border: 1px solid var(--admin-border);
}
/* In the Style split the note sits at the bottom of the preview half. */
.prev-note--live {
  position: absolute;
  bottom: 8px;
}
/* A small green pulse marking the preview as live (updates as you edit). */
.live-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: #22c55e;
  box-shadow: 0 0 0 0 color-mix(in srgb, #22c55e 60%, transparent);
  animation: live-pulse 2s ease-out infinite;
}
@keyframes live-pulse {
  0%   { box-shadow: 0 0 0 0 color-mix(in srgb, #22c55e 55%, transparent); }
  70%  { box-shadow: 0 0 0 5px color-mix(in srgb, #22c55e 0%, transparent); }
  100% { box-shadow: 0 0 0 0 color-mix(in srgb, #22c55e 0%, transparent); }
}
@media (prefers-reduced-motion: reduce) {
  .live-dot { animation: none; }
}

/* Region overlay highlighting the selected zone on the preview. */
.region-overlay {
  position: absolute;
  inset: 0;
  pointer-events: none;
  border: 2px solid var(--admin-accent);
  border-radius: 10px;
  box-shadow: inset 0 0 0 9999px color-mix(in srgb, var(--admin-accent) 8%, transparent);
}
.region-label {
  position: absolute;
  top: 6px;
  left: 6px;
  font-size: 9px;
  font-weight: 700;
  background: var(--admin-accent);
  color: #fff;
  padding: 1px 6px;
  border-radius: 4px;
}

/* ── Style: wide editor-beside-preview split ── */
.style-split {
  flex: 1;
  display: grid;
  grid-template-columns: 1fr 1fr;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
}
.style-cm {
  min-width: 0;
  min-height: 0;
  padding: 0.75rem;
  border-right: 1px solid var(--admin-border);
  display: flex;
}
.style-prev {
  /* inherits .preview-canvas */
}

/* Stack vertically on narrow widths. */
@media (max-width: 880px) {
  .style-split {
    grid-template-columns: 1fr;
    grid-template-rows: 1fr 1fr;
  }
  .style-cm {
    border-right: none;
    border-bottom: 1px solid var(--admin-border);
  }
}
</style>
