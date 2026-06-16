<script setup lang="ts">
import { ref, computed } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { getCard, putCard, CARD_EFFECTS } from '@/api/client'
import type { CardSpec, CardSlot } from '@/api/client'
import { usePageLoad } from '@/composables/usePageLoad'
import { useSaveState } from '@/composables/useSaveState'
import CardStructureEditor from '@/components/cards/CardStructureEditor.vue'
import CardCssEditor from '@/components/cards/CardCssEditor.vue'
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

// --- Editor panel groups (the theme editor's rail, scoped to one card) ---
const GROUPS: UiEditorGroup[] = [
  { key: 'structure', label: 'Structure', icon: 'i-carbon-list-boxes' },
  { key: 'style', label: 'Style', icon: 'i-carbon-code' },
  { key: 'effects', label: 'Effects', icon: 'i-carbon-magic-wand-filled' },
]
const activeGroup = ref('structure')

// --- State ---
const loadError = ref('')
// Editable key (only in create flows)
const newKey = ref('')
const spec = ref<CardSpec>({ style: '', slots: [{ region: 'title', source: 'name' } as CardSlot] })
const css = ref('')
// True after at least one successful save of a new card (enables iframe)
const savedOnce = ref(false)
// Cache-bust counter for the preview iframe
const bust = ref(0)
// Save baseline (slots + css), serialized — drives dirty tracking + Reset.
const baseline = ref('')

const { saving, saveStatus, error: saveError, save: doSave } = useSaveState()

// The key actually used for API calls and preview URLs.
// Existing cards: fixed to keyParam. Create flows: what the user typed.
const effectiveKey = computed(() =>
  isNew ? newKey.value.trim() : keyParam,
)

// Built-in slug detection — the API returns 403 on write; surface proactively too
const BUILTIN_SLUG = 'vanilla-base'
const isBuiltin = slug === BUILTIN_SLUG

// Preview iframe src: only meaningful once the card exists on disk
const previewSrc = computed(() => {
  const k = effectiveKey.value
  if (!k) return ''
  // theme-token-allow: card preview iframe renders the card style
  return `/api/themes/${encodeURIComponent(slug)}/card-styles/${encodeURIComponent(k)}/preview?v=${bust.value}`
})
// Show the iframe if: editing existing card (always), OR new card that has been saved once
const showPreview = computed(() => !isNew || savedOnce.value)

// Key validation: [A-Za-z0-9_-], 1–64 chars
function validateKey(k: string): string | null {
  if (!k) return 'Key is required.'
  if (!/^[A-Za-z0-9_-]{1,64}$/.test(k)) return 'Key must be 1–64 characters: letters, digits, underscore, or hyphen.'
  return null
}

// Inline key validation error (only shown in create flows)
const keyError = computed(() => isNew ? validateKey(newKey.value.trim()) : null)

// Serialized snapshot of the persistable card content (slots + css).
const snapshot = computed(() => JSON.stringify({ slots: spec.value.slots, css: css.value }))

// Dirty when the content diverges from the last-saved baseline. A brand-new
// card (create flow, not yet saved) is inherently savable once its key is
// valid — it doesn't exist on disk yet, so default slots still need a first
// save. (UiEditor disables Save on `!isDirty`, so this is the Save gate too.)
const isDirty = computed(() => {
  if (isBuiltin) return false
  if (isNew && !savedOnce.value) return !keyError.value
  return snapshot.value !== baseline.value
})

// --- Load ---
const { loading } = usePageLoad(async () => {
  if (!isNew) {
    // Editing an existing card
    const payload = await getCard(slug, keyParam)
    spec.value = { ...payload.spec }
    css.value = payload.css
  } else if (fromQuery) {
    // Duplicate from another card
    const payload = await getCard(slug, fromQuery)
    spec.value = { ...payload.spec }
    css.value = payload.css
  }
  // else: blank create — defaults already set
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
      css: css.value,
    }
    await putCard(slug, k, body)
    baseline.value = snapshot.value
    bust.value += 1
    if (isNew) {
      savedOnce.value = true
      // Switch to edit mode so subsequent saves hit the same key
      await router.replace(`/admin/themes/${slug}/cards/${encodeURIComponent(k)}`)
    }
  })
}

// Reset reverts unsaved edits to the loaded/last-saved content.
function reset() {
  const base = JSON.parse(baseline.value) as { slots: CardSlot[]; css: string }
  spec.value = { ...spec.value, slots: base.slots }
  css.value = base.css
}

function refreshPreview() {
  bust.value += 1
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

        <!-- Breadcrumb + card key. In edit mode the key is fixed (mono text);
             in the create flow it's an editable field with inline validation.
             The key input is labelled inline (not a block FormField) because the
             44px toolbar can't fit a label-above-input layout. -->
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

        <!-- Inline key error (create flow) -->
        <span v-if="isNew && newKey.trim() && keyError" class="text-xs text-red-600">{{ keyError }}</span>
      </template>

      <!-- Config: the active panel (Structure / Style / Effects) -->
      <template #config>
        <!-- Structure: ordered content slots (region ← source [+ effect]) -->
        <template v-if="activeGroup === 'structure'">
          <p class="text-[10px] text-admin-muted mb-3 leading-relaxed">
            Ordered slots. <span class="font-medium text-admin-fg">Source</span> is an
            allowlisted field — the one structured gate, so a card can only surface
            data Sakka ships. Everything else is CSS.
          </p>
          <CardStructureEditor
            :slots="spec.slots"
            @update:slots="s => { spec = { ...spec, slots: s } }"
          />
        </template>

        <!-- Style: the card's scoped CSS surface -->
        <template v-else-if="activeGroup === 'style'">
          <div class="flex items-center gap-2 mb-2">
            <h3 class="text-[10px] font-semibold text-admin-muted uppercase tracking-wider">Style</h3>
            <code class="font-mono text-[11px] text-admin-muted">.space-card--{{ effectiveKey || 'mycard' }}</code>
          </div>
          <CardCssEditor
            :model-value="css"
            :style-key="effectiveKey || undefined"
            @update:model-value="v => { css = v }"
          />
          <p class="text-[10px] text-admin-muted mt-3 leading-relaxed">
            Plain CSS, scoped to this card. Read theme tokens
            (<code class="font-mono">var(--font-display)</code>,
            <code class="font-mono">var(--border)</code>) so it stays in the
            theme's palette automatically.
          </p>
        </template>

        <!-- Effects: explanatory catalog of curated SVG filters -->
        <template v-else-if="activeGroup === 'effects'">
          <p class="text-[10px] text-admin-muted mb-3 leading-relaxed">
            Premade effects (SVG filters) you can't hand-write. Apply one by
            setting a slot's <span class="font-medium text-admin-fg">effect</span>
            in <span class="font-medium text-admin-fg">Structure</span>.
          </p>
          <div class="flex flex-col gap-1.5">
            <div
              v-for="fx in CARD_EFFECTS"
              :key="fx"
              class="flex items-center gap-2.5 px-2.5 py-2 rounded-md border border-admin-border bg-admin-surface"
            >
              <div class="i-carbon-magic-wand-filled text-base text-admin-accent shrink-0"></div>
              <div class="flex flex-col">
                <span class="text-xs font-medium text-admin-fg font-mono">{{ fx }}</span>
                <span class="text-[10px] text-admin-muted">Gooey title (SVG filter)</span>
              </div>
            </div>
          </div>
        </template>
      </template>

      <!-- Preview: the live card render -->
      <template #preview>
        <div class="flex-1 flex flex-col min-h-0 bg-admin-bg p-4">
          <template v-if="showPreview && effectiveKey">
            <!-- theme-token-allow: card renders on a literal white canvas (like the component fixture) -->
            <iframe :src="previewSrc" sandbox="allow-scripts" title="Card preview" class="flex-1 w-full rounded-lg border border-admin-border bg-white"></iframe>
          </template>
          <div v-else class="flex-1 flex items-center justify-center rounded-lg border border-dashed border-admin-border text-sm text-admin-muted text-center px-6">
            Save to preview the card.
          </div>
        </div>
      </template>
    </UiEditor>
  </template>
</template>
