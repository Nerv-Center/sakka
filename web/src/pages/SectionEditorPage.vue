<script setup lang="ts">
import { ref } from 'vue'
import { getSection, putSection, sectionPreview, POST_SOURCES } from '@/api/client'
import type { SectionSpec, SectionSlot } from '@/api/client'
import { useStyleEditor, type StyleCssModel } from '@/composables/useStyleEditor'
import CardStructureEditor from '@/components/cards/CardStructureEditor.vue'
import CardCssEditor from '@/components/cards/CardCssEditor.vue'
import CardEffects from '@/components/cards/CardEffects.vue'
import { regionBadge } from '@/components/cards/cardFriendly'
import { rekeySectionCss } from '@/components/cards/dimensionsCss'
import UiEditor from '@/components/ui/UiEditor.vue'
import type { UiEditorGroup } from '@/components/ui/UiEditor.vue'
import EditorToolbarNav from '@/components/ui/EditorToolbarNav.vue'
import { useI18n } from 'vue-i18n'

const { t } = useI18n()

// The post-section style editor — the section analogue of the card editor,
// sharing the same engine (useStyleEditor) and editing pieces (UiEditor shell,
// the parameterized CardStructureEditor/CardEffects with POST_SOURCES, the
// source-agnostic CardCssEditor). It differs from the card editor in two ways:
//   1. No Size panel. A section has no aspect ratio; arrangement is pure CSS, so
//      there is no managed dimensions block — userCss IS the stored CSS. There is
//      no compose/split round-trip; what you type is what is stored.
//   2. The CSS hook is `.section--<key>` (not `.space-card--<key>`), so the
//      duplicate / rename flow rekeys with rekeySectionCss.

// Editor panel groups (the section rail) — no Size panel.
const GROUPS: UiEditorGroup[] = [
  { key: 'structure', label: 'Structure', icon: 'i-carbon-list-boxes' },
  { key: 'style', label: 'Style', icon: 'i-carbon-code' },
  { key: 'effects', label: 'Effects', icon: 'i-carbon-magic-wand-filled' },
]

// Section CSS policy: the stored CSS is the hand-written CSS verbatim — no
// managed block to split. The `.section--<key>` selectors are rekeyed on load,
// preview, save, and rename so the rules always match what the preview renders.
const userCss = ref('')
const sectionCss: StyleCssModel = {
  userCss,
  applyLoaded(loaded) {
    userCss.value = loaded.replace(/\s+$/, '')
  },
  restore(baseCss, fromKey, toKey) {
    userCss.value = rekeySectionCss(baseCss, fromKey, toKey)
  },
  forKey(fromKey, toKey) {
    return rekeySectionCss(userCss.value, fromKey, toKey)
  },
  rekey(fromKey, toKey) {
    userCss.value = rekeySectionCss(userCss.value, fromKey, toKey)
  },
  validateForSave() {
    return null
  },
  syncToSaved(savedCss) {
    // The stored CSS IS userCss (keyed to the saved key), so fold it back in.
    userCss.value = savedCss
  },
}

// getSection's response contract allows an absent `slots` array (the Rust
// field carries #[serde(default)] without Option, so schemars marks it
// optional even though a real section always serializes it). The editor's
// in-memory model keeps the stronger "always an array" invariant, normalized
// on load.
type EditorSectionSpec = SectionSpec & { slots: SectionSlot[] }

const {
  slug, keyParam, isNew, effectiveKey, isBuiltin,
  activeGroup, styleActive,
  newKey, keyError,
  spec, selectedZone, updateSlots,
  previewHtml, previewError, previewHeight, onPreviewLoad,
  loading, loadError, saveError, saving, saveStatus, isDirty,
  save, reset, refreshPreview,
} = useStyleEditor<EditorSectionSpec, SectionSlot>({
  noun: 'section',
  routeBase: 'sections',
  blankSpec: () => ({ style: '', slots: [{ region: 'title', source: 'title' } as SectionSlot] }),
  api: {
    get: async (theme, key) => {
      const { spec, css } = await getSection(theme, key)
      return { spec: { ...spec, slots: spec.slots ?? [] }, css }
    },
    put: putSection,
    preview: sectionPreview,
  },
  css: sectionCss,
})
</script>

<template>
  <!-- Loading -->
  <template v-if="loading">
    <div class="px-8 py-5 bg-admin-surface border-b border-admin-border shrink-0">
      <h1 class="text-xl font-semibold text-admin-fg">{{ t('pages.sectionEditorPage.loading') }}</h1>
    </div>
    <div class="flex-1 flex items-center justify-center">
      <span class="text-sm text-admin-muted">{{ t('pages.sectionEditorPage.loadingSection') }}</span>
    </div>
  </template>

  <template v-else>
    <!-- Built-in (read-only) banner -->
    <div v-if="isBuiltin" class="px-6 py-2 bg-amber-50 text-amber-700 text-sm border-b border-amber-200 flex items-center gap-2 shrink-0">
      <div class="i-carbon-information text-base"></div>
      {{ t('pages.sectionEditorPage.builtInReadOnly') }}
    </div>

    <!-- Load error -->
    <div v-if="loadError" class="px-6 py-2 bg-red-50 text-red-700 text-sm border-b border-red-200 flex items-center gap-2 shrink-0">
      {{ loadError }}
      <button class="ml-auto text-red-400 hover:text-red-600 bg-transparent border-none cursor-pointer text-xs" @click="loadError = ''">{{ t('pages.sectionEditorPage.dismiss') }}</button>
    </div>

    <!-- Save error -->
    <div v-if="saveError" class="px-6 py-2 bg-red-50 text-red-700 text-sm border-b border-red-200 flex items-center gap-2 shrink-0">
      {{ saveError }}
      <button class="ml-auto text-red-400 hover:text-red-600 bg-transparent border-none cursor-pointer text-xs" @click="saveError = ''">{{ t('pages.sectionEditorPage.dismiss') }}</button>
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
          :badge="isBuiltin ? t('pages.sectionEditorPage.builtInBadge') : undefined"
          :badge-icon="isBuiltin ? 'i-carbon-locked' : undefined"
        >
          <div class="w-px h-5 bg-admin-border mx-1.5"></div>
        </EditorToolbarNav>

        <nav class="flex items-center gap-1.5 text-xs text-admin-muted">
          <span>{{ t('pages.sectionEditorPage.breadcrumbSections') }}</span>
          <span class="text-admin-border">/</span>
          <template v-if="isNew">
            <input
              v-model="newKey"
              data-testid="section-key"
              type="text"
              :aria-label="t('pages.sectionEditorPage.ariaLabelSectionKey')"
              class="w-44 px-2 py-1 text-xs font-mono rounded-md border-none ring-1 ring-admin-border bg-admin-surface text-admin-fg outline-none focus:ring-admin-accent"
              :placeholder="t('pages.sectionEditorPage.placeholderSectionKey')"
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
              {{ t('pages.sectionEditorPage.structureAnno') }}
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
              <iframe :srcdoc="previewHtml" sandbox="allow-same-origin" scrolling="no" :title="t('pages.sectionEditorPage.iframeTitle')" class="section-iframe" @load="onPreviewLoad"></iframe>
              <div v-if="!previewHtml" class="section-placeholder">{{ previewError || t('pages.sectionEditorPage.renderingPreview') }}</div>
            </div>
            <div class="prev-note prev-note--live"><span class="live-dot"></span>{{ t('pages.sectionEditorPage.prevNoteLive') }}</div>
          </div>
        </div>

        <!-- STRUCTURE / EFFECTS: section render, checkerboard canvas -->
        <div v-else class="preview-canvas">
          <div class="section-frame" :style="{ height: previewHeight + 'px' }">
            <!-- theme-token-allow: section renders on a literal white canvas -->
            <!-- allow-same-origin so the page's CSP `'self'` font URLs resolve; the CSP
                 (default-src 'none', no script-src) blocks scripts regardless. -->
            <iframe :srcdoc="previewHtml" sandbox="allow-same-origin" scrolling="no" :title="t('pages.sectionEditorPage.iframeTitle')" class="section-iframe" @load="onPreviewLoad"></iframe>
            <div v-if="!previewHtml" class="section-placeholder">{{ previewError || t('pages.sectionEditorPage.renderingPreview') }}</div>
            <!-- Region overlay: labels the selected zone's region on the preview -->
            <div
              v-if="previewHtml && activeGroup === 'structure' && selectedZone !== null && spec.slots[selectedZone]"
              class="region-overlay"
            >
              <span class="region-label">{{ regionBadge(spec.slots[selectedZone]!.region) }}</span>
            </div>
          </div>
          <div class="prev-note"><span class="live-dot"></span>{{ t('pages.sectionEditorPage.prevNoteVisitor') }}</div>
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
  background: var(--admin-bg);
  overflow: hidden;
}
.section-iframe {
  width: 100%;
  height: 100%;
  border: none;
  border-radius: 10px;
  background: var(--admin-bg);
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
