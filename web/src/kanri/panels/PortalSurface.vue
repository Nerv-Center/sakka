<script setup lang="ts">
/**
 * Space Portal — the scope-aware landing-page editor shell. Loads this space's
 * section data, owns persistence (save → updateSpaceSettings), and delegates
 * the section-list CRUD, field editing, and live preview to SectionsEditor.
 *
 * Only blog-type spaces get the editor: wiki/notes landings render the
 * theme's dedicated index templates, which ignore sections — a sections
 * editor there would be a dead control.
 *
 * Data model: the editor always shows the EFFECTIVE sections — explicit
 * `sections` when set, else the expansion of the `layout` preset (a client
 * mirror of the engine's resolve_sections). Saving writes the explicit list
 * and clears `layout`, leaving one source of truth.
 *
 * Row edits mutate known fields only and never rebuild section objects, so
 * props this editor has no controls for (full_bleed, background_image,
 * background_color on the section wrapper) survive a round-trip.
 */
import { ref, computed } from 'vue'
import { useI18n } from 'vue-i18n'
import {
  getSpace, getSpaceSectionTypes, listSpacePosts, updateSpaceSettings, getSettings, getHeroStyles,
} from '@/api/client'
import type { SpaceInfo, SpaceSection, SpaceSectionTypeDef, SpaceWithSections, PostEntry } from '@/api/types'
import { useSaveState } from '@/composables/useSaveState'
import { usePageLoad } from '@/composables/usePageLoad'
import { useAdminTheme } from '@/composables/useAdminTheme'
import { escHtml } from '@/kanri/portal/esc'
import EmptyState from '@/components/ui/EmptyState.vue'
import { blogLayoutPresets } from '@/components/ui/wireframes'
import SectionsEditor from './SectionsEditor.vue'
import CustomizationNotice from '@/kanri/settings/CustomizationNotice.vue'
import { isForbidden } from '@/api/http-error'
import { useSettingAnchor } from '@/settings/useSettingAnchor'
const root = ref<HTMLElement | null>(null)
useSettingAnchor(root)

const props = withDefaults(defineProps<{ scope: SpaceInfo; canCustomize?: boolean }>(), { canCustomize: false })
const emit = defineEmits<{ 'permission-denied': [] }>()
const { t } = useI18n()
// The preview renders in the admin's working light/dark mode.
const { resolvedMode } = useAdminTheme()

const isBlog = computed(() => props.scope.space_type === 'blog')

// ── State ────────────────────────────────────────────────────────────
const sections = ref<SpaceSection[]>([])
const original = ref('')
const catalog = ref<SpaceSectionTypeDef[]>([])
const posts = ref<PostEntry[]>([])
const themeSlug = ref('vanilla-base')
const heroModes = ref<Record<string, string>>({})

const { saving, saveStatus, error: saveError, save: doSave } = useSaveState()

const isDirty = computed(() => JSON.stringify(sections.value) !== original.value)

/** Client mirror of the engine's expand_preset (content/space.rs): presets are
 *  `posts` sections keyed by `section_style` (the arrangement). */
function expandPreset(name: string | null | undefined): SpaceSection[] {
  switch (name) {
    case 'magazine':
      return [{ type: 'posts', section_style: 'hero', limit: 4 }, { type: 'posts', section_style: 'grid' }]
    case 'masonry':
      return [{ type: 'posts', section_style: 'masonry' }]
    case 'list':
      return [{ type: 'posts', section_style: 'list' }]
    case 'broadsheet':
      return [
        { type: 'masthead' },
        { type: 'posts', section_style: 'lead', limit: 5 },
        { type: 'posts', section_style: 'columns' },
      ]
    default:
      return [{ type: 'posts', section_style: 'grid' }]
  }
}

function applySpace(space: SpaceWithSections) {
  // Effective sections: what resolve_sections renders for this space today.
  sections.value = space.sections?.length
    ? JSON.parse(JSON.stringify(space.sections))
    : expandPreset(space.layout)
  original.value = JSON.stringify(sections.value)
}

const loadError = ref('')
const { loading } = usePageLoad(async () => {
  if (!isBlog.value) return
  const [space, types, spacePosts] = await Promise.all([
    getSpace(props.scope.slug) as Promise<SpaceWithSections>,
    getSpaceSectionTypes(),
    listSpacePosts(props.scope.slug).catch(() => [] as PostEntry[]),
  ])
  applySpace(space)
  catalog.value = types
  posts.value = spacePosts
    .filter(p => !p.draft)
    .sort((a, b) => (b.date || '').localeCompare(a.date || ''))
  // The preview renders with the space's effective theme.
  try {
    themeSlug.value = props.scope.theme
      ?? ((await getSettings()).config.default_theme ?? 'vanilla-base')
  } catch { /* keep vanilla-base */ }
  // Resolve hero-style modes so the preview can distinguish carousel vs focus.
  heroModes.value = Object.fromEntries(
    await getHeroStyles(themeSlug.value).catch(() => [] as [string, string][]),
  )
}, loadError)

// ── Save ─────────────────────────────────────────────────────────────
function save() {
  if (!props.canCustomize) return
  doSave(async () => {
    try {
    // Explicit sections become the single source of truth; the preset name
    // would otherwise linger as invisible dead state.
    const updated = await updateSpaceSettings(props.scope.slug, {
      sections: sections.value,
      layout: '',
    }) as SpaceWithSections
    applySpace(updated)
    } catch (cause) {
      if (isForbidden(cause)) emit('permission-denied')
      throw cause
    }
  })
}

// ── Preview header ────────────────────────────────────────────────────
// Mirror of the old buildPreviewHtml site-header block (lines 298-300):
// the space preview must show the site-header nav, not a blank top.
const previewHeader = computed(() =>
  `<header class="site-header sakka-site-header"><nav class="site-nav"><a href="#" class="site-title"><span>${escHtml(props.scope.name)}</span></a></nav></header>`,
)


const publicPath = computed(() => `/blogs/${props.scope.slug}/`)
</script>

<template>
  <div v-if="!isBlog" class="portal-punt">
    <div class="crumb">{{ scope.slug }} <span class="sep">/</span> {{ t('kanri.panels.portalSurface.crumb') }}</div>
    <h2 class="title">{{ t('kanri.panels.portalSurface.title') }}</h2>
    <EmptyState icon="i-carbon-template" data-testid="portal-non-blog">
      <p>{{ t('kanri.panels.portalSurface.nonBlogExplanation', { spaceType: scope.space_type }) }}</p>
    </EmptyState>
  </div>

  <div v-else-if="loading" class="portal-punt">
    <p class="muted">{{ t('kanri.panels.portalSurface.loading') }}</p>
  </div>

  <div v-else ref="root" class="portal" data-testid="space-portal" data-setting-id="sections">
    <div class="portal-head">
      <div>
        <div class="crumb">{{ scope.slug }} <span class="sep">/</span> {{ t('kanri.panels.portalSurface.crumb') }}</div>
        <h2 class="title">{{ t('kanri.panels.portalSurface.title') }}</h2>
        <p class="muted">{{ t('kanri.panels.portalSurface.landingPageNote', { path: publicPath }) }}</p>
      </div>
      <div class="head-actions">
        <span v-if="saveStatus === 'saved'" class="save-status">{{ t('kanri.panels.portalSurface.saved') }}</span>
        <button class="btn-save" :disabled="!canCustomize || !isDirty || saving" data-testid="portal-save" @click="save">
          {{ saving ? t('kanri.panels.portalSurface.saving') : t('kanri.panels.portalSurface.save') }}
        </button>
      </div>
    </div>
    <CustomizationNotice v-if="!canCustomize" />
    <p v-if="loadError" class="error">{{ loadError }}</p>
    <p v-if="saveError" class="error">{{ saveError }}</p>

    <SectionsEditor
      :readonly="!canCustomize"
      :scope="scope"
      v-model="sections"
      :section-types="catalog"
      :posts="posts"
      :hero-modes="heroModes"
      :theme="themeSlug"
      :mode="resolvedMode"
      :brand="scope.name"
      :preview-header="previewHeader"
      :presets="blogLayoutPresets"
      :expand-preset="expandPreset"
    />
  </div>
</template>

<style scoped>
/* The portal shell is a flex column: fixed head + full-height SectionsEditor.
 * SectionsEditor owns its own two-column grid (editor-col + preview-col). */
.portal {
  container: space-portal / inline-size;
  min-width: 0;
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 0;
}
.portal-punt { padding: 28px; max-width: 720px; }

.portal-head {
  display: flex; align-items: flex-start; justify-content: space-between;
  gap: 12px; padding: 22px 22px 14px 28px; flex-shrink: 0;
}
.head-actions { display: flex; align-items: center; gap: 8px; }
.crumb {
  font-family: 'JetBrains Mono', ui-monospace, monospace; font-size: 10px;
  letter-spacing: .12em; text-transform: uppercase; color: var(--admin-accent);
}
.crumb .sep { opacity: .4; margin: 0 5px; }
.title { font-size: 22px; font-weight: 600; letter-spacing: -0.01em; margin: 6px 0 4px; color: var(--admin-fg); }
.muted { color: var(--admin-muted); font-size: 13px; }
.error { color: var(--admin-danger); font-size: 13px; margin: 0 28px 8px; }
.save-status { font-size: 12px; color: var(--admin-muted); }
.btn-save {
  padding: 6px 16px; border-radius: 6px; border: none; cursor: pointer;
  background: var(--admin-accent); color: var(--admin-accent-fg, #fff);
  font-size: 13px; font-weight: 600;
}
.btn-save:disabled { opacity: .45; cursor: default; }
@container space-portal (max-width: 42rem) {
  .portal-head { flex-wrap: wrap; padding: .75rem; }
  .head-actions { margin-left: auto; }
  .btn-save { min-height: 2.75rem; }
}
</style>
