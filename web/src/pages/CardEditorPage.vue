<script setup lang="ts">
import { ref, computed } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { getCard, putCard } from '@/api/client'
import type { CardSpec, CardSlot } from '@/api/client'
import { usePageLoad } from '@/composables/usePageLoad'
import { useSaveState } from '@/composables/useSaveState'
import CardStructureEditor from '@/components/cards/CardStructureEditor.vue'
import CardCssEditor from '@/components/cards/CardCssEditor.vue'
import CardDimensions, { type CardDimensions as CardDims } from '@/components/cards/CardDimensions.vue'
import CardEffects from '@/components/cards/CardEffects.vue'
import { regionBadge } from '@/components/cards/cardFriendly'
import { composeCardCss, splitCardCss, DEFAULT_DIMENSIONS } from '@/components/cards/dimensionsCss'
import UiEditor from '@/components/ui/UiEditor.vue'
import type { UiEditorGroup } from '@/components/ui/UiEditor.vue'
import EditorToolbarNav from '@/components/ui/EditorToolbarNav.vue'

const route = useRoute()
const router = useRouter()

const slug = route.params.slug as string
const keyParam = route.params.key as string
const fromQuery = route.query.from as string | undefined

// Whether this is a create flow vs an existing-card edit
const isNew = keyParam === 'new'

// --- Editor panel groups (the card editor's rail) ---
const GROUPS: UiEditorGroup[] = [
  { key: 'structure', label: 'Structure', icon: 'i-carbon-list-boxes' },
  { key: 'size', label: 'Size', icon: 'i-carbon-fit-to-screen' },
  { key: 'style', label: 'Style', icon: 'i-carbon-code' },
  { key: 'effects', label: 'Effects', icon: 'i-carbon-magic-wand-filled' },
]
const activeGroup = ref('structure')

// The Style panel uses a wide editor-beside-preview split, so its config goes
// in the preview area, not the narrow side rail. Suppress the side panel there.
const styleActive = computed(() => activeGroup.value === 'style')

// --- State ---
const loadError = ref('')
// Editable key (only in create flows)
const newKey = ref('')
const spec = ref<CardSpec>({ style: '', slots: [{ region: 'title', source: 'name' } as CardSlot] })
// The user's hand-written Style CSS — kept SEPARATE from the managed
// dimensions block. composeCardCss merges them on save; splitCardCss pulls
// them apart on load, so Size and Style never clobber each other.
const userCss = ref('')
const dimensions = ref<CardDims>({ ...DEFAULT_DIMENSIONS })
// The currently selected structure zone (drives the inline config + the
// labelled overlay highlighting the matching region on the preview).
const selectedZone = ref<number | null>(null)
// True after at least one successful save of a new card (enables iframe)
const savedOnce = ref(false)
// Cache-bust counter for the preview iframe
const bust = ref(0)
// Save baseline (slots + css), serialized — drives dirty tracking + Reset.
const baseline = ref('')

const { saving, saveStatus, error: saveError, save: doSave } = useSaveState()

// The key actually used for API calls and preview URLs.
const effectiveKey = computed(() =>
  isNew ? newKey.value.trim() : keyParam,
)

// Built-in slug detection — the API returns 403 on write; surface proactively too
const BUILTIN_SLUG = 'vanilla-base'
const isBuiltin = slug === BUILTIN_SLUG

// The persisted CSS = user CSS + managed dimensions block. This is what goes
// to the server and what the snapshot/baseline track.
const composedCss = computed(() =>
  composeCardCss(userCss.value, dimensions.value, effectiveKey.value || 'mycard'),
)

// Preview iframe src: only meaningful once the card exists on disk
const previewSrc = computed(() => {
  const k = effectiveKey.value
  if (!k) return ''
  // theme-token-allow: card preview iframe renders the card style
  return `/api/themes/${encodeURIComponent(slug)}/card-styles/${encodeURIComponent(k)}/preview?v=${bust.value}`
})
const showPreview = computed(() => !isNew || savedOnce.value)

// Key validation: [A-Za-z0-9_-], 1–64 chars
function validateKey(k: string): string | null {
  if (!k) return 'Key is required.'
  if (!/^[A-Za-z0-9_-]{1,64}$/.test(k)) return 'Key must be 1–64 characters: letters, digits, underscore, or hyphen.'
  return null
}

const keyError = computed(() => isNew ? validateKey(newKey.value.trim()) : null)

// Serialized snapshot of the persistable card content (slots + composed css).
const snapshot = computed(() => JSON.stringify({ slots: spec.value.slots, css: composedCss.value }))

const isDirty = computed(() => {
  if (isBuiltin) return false
  if (isNew && !savedOnce.value) return !keyError.value
  return snapshot.value !== baseline.value
})

// --- Load ---
const { loading } = usePageLoad(async () => {
  let loadedCss = ''
  if (!isNew) {
    const payload = await getCard(slug, keyParam)
    spec.value = { ...payload.spec }
    loadedCss = payload.css
  } else if (fromQuery) {
    const payload = await getCard(slug, fromQuery)
    spec.value = { ...payload.spec }
    loadedCss = payload.css
  }
  // Split the fetched CSS: the managed dimensions block populates the Size
  // panel; the remainder is the hand-written Style CSS.
  const split = splitCardCss(loadedCss)
  userCss.value = split.userCss
  dimensions.value = split.dimensions
  baseline.value = snapshot.value
}, loadError)

// --- Save ---
function save() {
  if (isBuiltin) return
  if (isNew) {
    const err = validateKey(newKey.value.trim())
    if (err) {
      saveError.value = err
      return
    }
  }
  doSave(async () => {
    const k = effectiveKey.value
    const body = {
      spec: { ...spec.value, style: k, slots: spec.value.slots },
      css: composedCss.value,
    }
    await putCard(slug, k, body)
    baseline.value = snapshot.value
    bust.value += 1
    if (isNew) {
      savedOnce.value = true
      await router.replace(`/admin/themes/${slug}/cards/${encodeURIComponent(k)}`)
    }
  })
}

// Reset reverts unsaved edits (slots + css split back into user/dimensions).
function reset() {
  const base = JSON.parse(baseline.value) as { slots: CardSlot[]; css: string }
  spec.value = { ...spec.value, slots: base.slots }
  const split = splitCardCss(base.css)
  userCss.value = split.userCss
  dimensions.value = split.dimensions
  selectedZone.value = null
}

function refreshPreview() {
  bust.value += 1
}

function updateSlots(s: CardSlot[]) {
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
      <span class="text-sm text-admin-muted">Loading card...</span>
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
      <!-- Toolbar: back to the theme + a breadcrumb scoped to this card -->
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
          <span>Cards</span>
          <span class="text-admin-border">/</span>
          <template v-if="isNew">
            <input
              v-model="newKey"
              data-testid="card-key"
              type="text"
              aria-label="Card key"
              class="w-44 px-2 py-1 text-xs font-mono rounded-md border-none ring-1 ring-admin-border bg-admin-surface text-admin-fg outline-none focus:ring-admin-accent"
              placeholder="my-card"
              autocomplete="off"
              spellcheck="false"
            >
          </template>
          <span v-else class="font-mono text-admin-fg font-medium">{{ keyParam }}</span>
        </nav>

        <span v-if="isNew && newKey.trim() && keyError" class="text-xs text-red-600">{{ keyError }}</span>
      </template>

      <!-- Config: Structure / Size / Effects (Style lives in the wide split below) -->
      <template #config>
        <!-- Structure: visual zone stack -->
        <template v-if="activeGroup === 'structure'">
          <CardStructureEditor
            :slots="spec.slots"
            :selected="selectedZone"
            @update:slots="updateSlots"
            @update:selected="v => { selectedZone = v }"
          />
          <div class="anno">
            <div class="i-carbon-information text-base text-admin-accent shrink-0 mt-px"></div>
            <span>
              The <b>source</b> stays the safety gate — a card can only surface
              fields Sakka ships — but you pick from plain-language options, not
              raw field names.
            </span>
          </div>
        </template>

        <!-- Size: aspect ratio + density -->
        <template v-else-if="activeGroup === 'size'">
          <CardDimensions v-model="dimensions" />
          <div class="anno">
            <div class="i-carbon-information text-base text-admin-accent shrink-0 mt-px"></div>
            <span>
              Shape (ratio) + density (a min-width floor) keep the card responsive —
              a fixed width can't flex with the grid. These compose into a managed
              CSS block, separate from your Style CSS.
            </span>
          </div>
        </template>

        <!-- Effects: pick-and-see gallery applied per zone -->
        <template v-else-if="activeGroup === 'effects'">
          <CardEffects
            :slots="spec.slots"
            @update:slots="updateSlots"
          />
        </template>
      </template>

      <!-- Preview: constrained card render (+ Style split when style is active) -->
      <template #preview>
        <!-- STYLE: editor beside the preview, full height, ~half each -->
        <div v-if="styleActive" class="style-split">
          <div class="style-cm">
            <CardCssEditor
              :model-value="userCss"
              :style-key="effectiveKey || undefined"
              :on-save="save"
              @update:model-value="v => { userCss = v }"
            />
          </div>
          <div class="style-prev preview-canvas">
            <div class="card-frame">
              <template v-if="showPreview && effectiveKey">
                <!-- theme-token-allow: card renders on a literal white canvas -->
                <iframe :src="previewSrc" sandbox="allow-scripts" title="Card preview" class="card-iframe"></iframe>
              </template>
              <div v-else class="card-placeholder">Save to preview the card.</div>
            </div>
          </div>
        </div>

        <!-- STRUCTURE / SIZE / EFFECTS: constrained card, checkerboard canvas -->
        <div v-else class="preview-canvas">
          <div class="card-frame">
            <template v-if="showPreview && effectiveKey">
              <!-- theme-token-allow: card renders on a literal white canvas -->
              <iframe :src="previewSrc" sandbox="allow-scripts" title="Card preview" class="card-iframe"></iframe>
              <!-- Region overlay: labels the selected zone's region on the card -->
              <div
                v-if="activeGroup === 'structure' && selectedZone !== null && spec.slots[selectedZone]"
                class="region-overlay"
              >
                <span class="region-label">{{ regionBadge(spec.slots[selectedZone]!.region) }}</span>
              </div>
            </template>
            <div v-else class="card-placeholder">Save to preview the card.</div>
          </div>
          <div class="prev-note">constrained to a real card width — not full-pane</div>
        </div>
      </template>
    </UiEditor>
  </template>
</template>

<style scoped>
/* Inline annotation note used under the Structure / Size panels. */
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

/* ── Preview canvas: checkerboard, with a CONSTRAINED card (the sizing fix) ── */
.preview-canvas {
  flex: 1;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  min-width: 0;
  position: relative;
  padding: 1.5rem;
  background-color: var(--admin-bg);
  background-image:
    linear-gradient(45deg, color-mix(in srgb, var(--admin-border) 40%, transparent) 25%, transparent 25%),
    linear-gradient(-45deg, color-mix(in srgb, var(--admin-border) 40%, transparent) 25%, transparent 25%),
    linear-gradient(45deg, transparent 75%, color-mix(in srgb, var(--admin-border) 40%, transparent) 75%),
    linear-gradient(-45deg, transparent 75%, color-mix(in srgb, var(--admin-border) 40%, transparent) 75%);
  background-size: 16px 16px;
  background-position: 0 0, 0 8px, 8px -8px, -8px 0;
}
/* The card sits at a representative width — not the full pane. */
.card-frame {
  position: relative;
  width: 360px;
  max-width: 100%;
  height: 420px;
  max-height: 100%;
  border-radius: 10px;
  box-shadow: 0 2px 12px rgba(16, 18, 29, 0.16);
  background: #fff;
  overflow: hidden;
}
.card-iframe {
  width: 100%;
  height: 100%;
  border: none;
  border-radius: 10px;
  background: #fff;
}
.card-placeholder {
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
  font-size: 10.5px;
  color: var(--admin-muted);
  background: var(--admin-surface);
  padding: 2px 8px;
  border-radius: 999px;
  border: 1px solid var(--admin-border);
}

/* Region overlay highlighting the selected zone on the preview card. */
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

/* ── Style: wide editor-beside-preview split (mockup section 3) ── */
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
