<script setup lang="ts">
import { ref, computed } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { getCard, putCard } from '@/api/client'
import type { CardSpec, CardSlot } from '@/api/client'
import { usePageLoad } from '@/composables/usePageLoad'
import { useSaveState } from '@/composables/useSaveState'
import CardStructureEditor from '@/components/cards/CardStructureEditor.vue'
import CardCssEditor from '@/components/cards/CardCssEditor.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'

const route = useRoute()
const router = useRouter()

const slug = route.params.slug as string
const keyParam = route.params.key as string
const fromQuery = route.query.from as string | undefined

// Whether this is a create flow vs an existing-card edit
const isNew = keyParam === 'new'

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
}, loadError)

// --- Save ---
function save() {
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
    bust.value += 1
    if (isNew) {
      savedOnce.value = true
      // Switch to edit mode so subsequent saves hit the same key
      await router.replace(`/admin/themes/${slug}/cards/${encodeURIComponent(k)}`)
    }
  })
}
</script>

<template>
  <div class="flex-1 overflow-y-auto p-8">
    <LoadingPlaceholder v-if="loading" text="Loading card..." />

    <template v-else>
      <!-- Breadcrumb -->
      <nav class="crumb">
        <router-link to="/admin/themes">Themes</router-link>
        <span class="sep">›</span>
        <router-link :to="`/admin/themes/${slug}`">{{ slug }}</router-link>
        <span class="sep">›</span>
        <span>Cards</span>
        <span class="sep">›</span>
        <span class="here">{{ isNew ? 'new' : keyParam }}</span>
      </nav>

      <!-- Built-in warning -->
      <div v-if="isBuiltin" class="banner-info">
        Built-in theme is read-only — duplicate it to a custom theme to edit.
      </div>

      <!-- Load error -->
      <ErrorBanner v-if="loadError" :message="loadError" @dismiss="loadError = ''" />

      <!-- Save error -->
      <ErrorBanner v-if="saveError" :message="saveError" @dismiss="saveError = ''" />

      <!-- Top bar: save button + saved indicator -->
      <div class="top-bar">
        <div class="top-bar-left">
          <span v-if="!isNew" class="key-display">{{ keyParam }}</span>
        </div>
        <div class="top-bar-right">
          <span v-if="saveStatus === 'saved'" class="saved-label">Saved</span>
          <button
            class="save-btn"
            :disabled="saving || isBuiltin || (isNew && !!keyError)"
            @click="save"
          >
            {{ saving ? 'Saving…' : 'Save' }}
          </button>
        </div>
      </div>

      <!-- Two-column layout -->
      <div class="editor-layout">
        <!-- Left: controls -->
        <div class="editor-left">
          <!-- Key field (create flows only) -->
          <div v-if="isNew" class="field-group">
            <label class="field-label" for="card-key-input">Card key</label>
            <input
              id="card-key-input"
              v-model="newKey"
              data-testid="card-key"
              type="text"
              class="field-input"
              placeholder="my-card"
              autocomplete="off"
              spellcheck="false"
            />
            <span v-if="newKey.trim() && keyError" class="field-error">{{ keyError }}</span>
          </div>

          <!-- Structure editor -->
          <div class="field-group">
            <div class="field-label">Slots</div>
            <CardStructureEditor
              :slots="spec.slots"
              @update:slots="s => { spec = { ...spec, slots: s } }"
            />
          </div>

          <!-- CSS editor -->
          <div class="field-group">
            <div class="field-label">CSS</div>
            <CardCssEditor
              :model-value="css"
              :style-key="effectiveKey || undefined"
              @update:model-value="v => { css = v }"
            />
          </div>
        </div>

        <!-- Right: preview -->
        <div class="editor-right">
          <div class="field-label">Preview</div>
          <div class="preview-box">
            <template v-if="showPreview && effectiveKey">
              <!-- theme-token-allow: card preview iframe renders the card style -->
              <iframe
                :src="previewSrc"
                sandbox="allow-scripts"
                class="preview-iframe"
                title="Card preview"
              ></iframe>
            </template>
            <div v-else class="preview-placeholder">
              Save to preview the card.
            </div>
          </div>
        </div>
      </div>
    </template>
  </div>
</template>

<style scoped>
.crumb {
  font-size: 0.78rem;
  color: #9ca3af;
  margin-bottom: 0.9rem;
  display: flex;
  align-items: center;
  gap: 0.45rem;
}
.crumb a { color: #6b7280; text-decoration: none; }
.crumb a:hover { color: #4338ca; }
.crumb .sep { color: #d1d5db; }
.crumb .here { color: #1f2937; font-weight: 600; }

.banner-info {
  margin-bottom: 0.85rem;
  padding: 0.65rem 1rem;
  background: #fef3c7;
  color: #92400e;
  border: 1px solid #fde68a;
  border-radius: 8px;
  font-size: 0.82rem;
}

.top-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 1.25rem;
  gap: 1rem;
}
.top-bar-left {
  display: flex;
  align-items: center;
  gap: 0.75rem;
}
.key-display {
  font-family: ui-monospace, monospace;
  font-size: 1.05rem;
  font-weight: 600;
  color: #1f2937;
}
.top-bar-right {
  display: flex;
  align-items: center;
  gap: 0.75rem;
}
.saved-label {
  font-size: 0.78rem;
  color: #15803d;
  font-weight: 600;
}
.save-btn {
  font-size: 0.82rem;
  font-weight: 600;
  padding: 0.42rem 1.1rem;
  border-radius: 7px;
  border: none;
  background: #6366f1;
  color: #fff;
  cursor: pointer;
  transition: background 0.15s;
}
.save-btn:hover:not(:disabled) { background: #4f46e5; }
.save-btn:disabled { opacity: 0.55; cursor: default; }

.editor-layout {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 1.5rem;
  align-items: start;
}
@media (max-width: 900px) {
  .editor-layout { grid-template-columns: 1fr; }
}

.editor-left { display: flex; flex-direction: column; gap: 1.25rem; }
.editor-right { display: flex; flex-direction: column; gap: 0.5rem; }

.field-group { display: flex; flex-direction: column; gap: 0.4rem; }
.field-label {
  font-size: 0.7rem;
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.06em;
  color: #6b7280;
}
.field-input {
  font-family: ui-monospace, monospace;
  font-size: 0.88rem;
  border: 1px solid #d1d5db;
  border-radius: 7px;
  padding: 0.45rem 0.65rem;
  outline: none;
  transition: border-color 0.15s;
  background: #fff;
  color: #111827;
  width: 100%;
  box-sizing: border-box;
}
.field-input:focus { border-color: #6366f1; }
.field-error { font-size: 0.72rem; color: #dc2626; }

.preview-box {
  border: 1px solid #e5e7eb;
  border-radius: 10px;
  overflow: hidden;
  background: #f9fafb;
  min-height: 320px;
  display: flex;
  flex-direction: column;
}
.preview-iframe {
  flex: 1;
  width: 100%;
  border: none;
  min-height: 320px;
  background: #fff;
}
.preview-placeholder {
  flex: 1;
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 0.82rem;
  color: #9ca3af;
  padding: 2rem;
  text-align: center;
}
</style>
