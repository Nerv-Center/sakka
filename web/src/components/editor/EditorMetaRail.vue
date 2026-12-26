<script setup lang="ts">
import { ref, watch, onMounted, computed } from 'vue'
import { useI18n } from 'vue-i18n'
import OutlinePanel from './OutlinePanel.vue'
import BacklinksPanel from './BacklinksPanel.vue'
import ForwardLinksPanel from './ForwardLinksPanel.vue'
import NoteInfoSection from './NoteInfoSection.vue'
import LocalGraphView from './LocalGraphView.vue'
import { useForwardLinks } from '@/composables/useForwardLinks'
import { useLocalGraph } from '@/composables/useLocalGraph'
import { useEditorState } from '@/composables/useEditorState'
import { getBacklinks } from '@/api/client'
import { STORAGE_KEYS } from '@/utils/storage-keys'
import type { BacklinkRef } from '@/api/types'
import type { SlugInfo } from '@/editor/resolveWikilinksFrontend'

const props = defineProps<{
  body: string
  spaceSlug: string
  postSlug: string
  cursorLine: number
  /**
   * Optional pre-fetched set of known post slugs. Not done yet: wiring this
   * from the autocomplete cache. The caller leaves it empty for now, so ALL
   * forward links are treated as resolved — the broken styling only activates
   * once the slug cache exists.
   */
  knownSlugs?: Set<string>
  /** Current note's license (null = inherit from site default). */
  license?: string | null
  /** Site-level default license (from siteConfig). */
  defaultLicense?: string | null
  /**
   * Optional O(1) slug → info map for resolving forward link titles.
   * Comes from useNotesEditor's slugInfoMap. When absent, forward
   * links are shown with slug-as-title and marked unresolved.
   */
  slugMap?: Map<string, SlugInfo>
}>()

const emit = defineEmits<{
  'navigate': [slug: string, categorySlug?: string]
  'rename-slug': []
  'change-license': []
  'delete': []
}>()

const { t } = useI18n()

// ── Backlinks ────────────────────────────────────────────────────────────────

const backlinks    = ref<BacklinkRef[]>([])
const backlinkLoading = ref(false)
const backlinkError   = ref<string | null>(null)

async function fetchBacklinks() {
  backlinkLoading.value = true
  backlinkError.value   = null
  try {
    backlinks.value = await getBacklinks(props.spaceSlug, props.postSlug)
  } catch {
    backlinkError.value = t('editor.metaRail.backlinks.error')
  } finally {
    backlinkLoading.value = false
  }
}

onMounted(fetchBacklinks)
watch(() => props.postSlug, fetchBacklinks)

// ── Forward links ────────────────────────────────────────────────────────────

// If no slug cache is provided, use an empty Set — every forward link
// is treated as resolved. Not done yet: wiring the autocomplete cache in.
const bodyRef = computed(() => props.body)
const knownRef = computed(() => props.knownSlugs ?? new Set<string>())
const { links: forwardLinks } = useForwardLinks(bodyRef, knownRef)

// ── Local graph ───────────────────────────────────────────────────────────────

// Title and category come from the singleton editor state (set by usePostEditor).
const es = useEditorState()
const currentTitle    = computed(() => es.title.value)
const currentCategory = computed(() => es.selectedCategory.value)
const slugMapRef      = computed(() => props.slugMap ?? new Map<string, SlugInfo>())
const forwardSlugsRef = computed(() => forwardLinks.value.map(l => l.slug))

const { data: graphData } = useLocalGraph({
  currentSlug:     computed(() => props.postSlug),
  currentTitle,
  currentCategory,
  backlinks:       computed(() => backlinks.value),
  forwardSlugs:    forwardSlugsRef,
  slugMap:         slugMapRef,
})

const graphNodeCount = computed(
  () => graphData.value.incoming.length + graphData.value.outgoing.length,
)

// ── Section open/closed state (persisted in localStorage) ────────────────────

function loadBool(key: string, def: boolean): boolean {
  const v = localStorage.getItem(key)
  return v === null ? def : v === 'true'
}

function saveBool(key: string, val: boolean) {
  localStorage.setItem(key, String(val))
}

const outlineOpen      = ref(loadBool(STORAGE_KEYS.META_RAIL_OUTLINE_OPEN, true))
const backlinksOpen    = ref(loadBool(STORAGE_KEYS.META_RAIL_BACKLINKS_OPEN, true))
const forwardLinksOpen = ref(loadBool(STORAGE_KEYS.META_RAIL_FORWARD_LINKS_OPEN, true))
const graphOpen        = ref(loadBool(STORAGE_KEYS.META_RAIL_GRAPH_OPEN, false))
const noteInfoOpen     = ref(loadBool(STORAGE_KEYS.META_RAIL_NOTE_INFO_OPEN, false))

watch(outlineOpen,      v => saveBool(STORAGE_KEYS.META_RAIL_OUTLINE_OPEN, v))
watch(backlinksOpen,    v => saveBool(STORAGE_KEYS.META_RAIL_BACKLINKS_OPEN, v))
watch(forwardLinksOpen, v => saveBool(STORAGE_KEYS.META_RAIL_FORWARD_LINKS_OPEN, v))
watch(graphOpen,        v => saveBool(STORAGE_KEYS.META_RAIL_GRAPH_OPEN, v))
watch(noteInfoOpen,     v => saveBool(STORAGE_KEYS.META_RAIL_NOTE_INFO_OPEN, v))

// ── Event forwarding ─────────────────────────────────────────────────────────

function onBacklinkNavigate(slug: string, categorySlug: string) {
  emit('navigate', slug, categorySlug)
}

function onForwardNavigate(slug: string) {
  emit('navigate', slug)
}

// Create-new emits a navigate with no category for now.
function onForwardCreateNew(slug: string) {
  emit('navigate', slug)
}

function onNoteInfoRenameSlug() {
  emit('rename-slug')
}

function onNoteInfoChangeLicense() {
  emit('change-license')
}

function onNoteInfoDelete() {
  emit('delete')
}
</script>

<template>
  <aside class="meta-rail">
    <!-- ── Outline section ──────────────────────────────────────────── -->
    <section class="meta-section" data-testid="meta-section-outline">
      <button
        class="section-hdr"
        :class="{ collapsed: !outlineOpen }"
        :aria-expanded="outlineOpen"
        :aria-controls="'meta-outline-body'"
        @click="outlineOpen = !outlineOpen"
      >
        <span
          class="chevron i-carbon-chevron-down"
          :class="{ 'chevron-closed': !outlineOpen }"
          aria-hidden="true"
        />
        {{ t('editor.outlinePanel.title') }}
      </button>
      <div
        v-if="outlineOpen"
        id="meta-outline-body"
        class="section-body"
        data-testid="meta-outline-body"
      >
        <OutlinePanel
          :body="body"
          :cursor-line="cursorLine"
          side="right"
        />
      </div>
    </section>

    <!-- ── Backlinks section ────────────────────────────────────────── -->
    <section class="meta-section" data-testid="meta-section-backlinks">
      <button
        class="section-hdr"
        :class="{ collapsed: !backlinksOpen }"
        :aria-expanded="backlinksOpen"
        :aria-controls="'meta-backlinks-body'"
        @click="backlinksOpen = !backlinksOpen"
      >
        <span
          class="chevron i-carbon-chevron-down"
          :class="{ 'chevron-closed': !backlinksOpen }"
          aria-hidden="true"
        />
        {{ t('editor.metaRail.backlinks.title') }}
        <span v-if="backlinks.length > 0" class="count">{{ backlinks.length }}</span>
      </button>
      <div
        v-if="backlinksOpen"
        id="meta-backlinks-body"
        class="section-body"
        data-testid="meta-backlinks-body"
      >
        <BacklinksPanel
          :backlinks="backlinks"
          :loading="backlinkLoading"
          :error="backlinkError"
          :current-slug="postSlug"
          @navigate="onBacklinkNavigate"
          @retry="fetchBacklinks"
        />
      </div>
    </section>

    <!-- ── Links from this note section ────────────────────────────── -->
    <section class="meta-section" data-testid="meta-section-forward-links">
      <button
        class="section-hdr"
        :class="{ collapsed: !forwardLinksOpen }"
        :aria-expanded="forwardLinksOpen"
        :aria-controls="'meta-forward-links-body'"
        @click="forwardLinksOpen = !forwardLinksOpen"
      >
        <span
          class="chevron i-carbon-chevron-down"
          :class="{ 'chevron-closed': !forwardLinksOpen }"
          aria-hidden="true"
        />
        {{ t('editor.metaRail.forwardLinks.title') }}
        <span v-if="forwardLinks.length > 0" class="count">{{ forwardLinks.length }}</span>
      </button>
      <div
        v-if="forwardLinksOpen"
        id="meta-forward-links-body"
        class="section-body"
        data-testid="meta-forward-links-body"
      >
        <ForwardLinksPanel
          :links="forwardLinks"
          @navigate="onForwardNavigate"
          @create-new="onForwardCreateNew"
        />
      </div>
    </section>

    <!-- ── Local graph section ────────────────────────────────────────── -->
    <section class="meta-section" data-testid="meta-section-graph">
      <button
        class="section-hdr"
        :class="{ collapsed: !graphOpen }"
        :aria-expanded="graphOpen"
        :aria-controls="'meta-graph-body'"
        @click="graphOpen = !graphOpen"
      >
        <span
          class="chevron i-carbon-chevron-down"
          :class="{ 'chevron-closed': !graphOpen }"
          aria-hidden="true"
        />
        {{ t('editor.metaRail.graph.title') }}
        <span v-if="graphNodeCount > 0" class="count">{{ graphNodeCount }}</span>
      </button>
      <div
        v-if="graphOpen"
        id="meta-graph-body"
        class="section-body"
        data-testid="meta-graph-body"
      >
        <LocalGraphView
          :data="graphData"
          @navigate="slug => emit('navigate', slug)"
        />
      </div>
    </section>

    <!-- ── Note info section (slug rename, license, delete) ─────────── -->
    <section class="meta-section" data-testid="meta-section-note-info">
      <button
        class="section-hdr"
        :class="{ collapsed: !noteInfoOpen }"
        :aria-expanded="noteInfoOpen"
        :aria-controls="'meta-note-info-body'"
        @click="noteInfoOpen = !noteInfoOpen"
      >
        <span
          class="chevron i-carbon-chevron-down"
          :class="{ 'chevron-closed': !noteInfoOpen }"
          aria-hidden="true"
        />
        {{ t('editor.metaRail.noteInfo.title') }}
      </button>
      <div
        v-if="noteInfoOpen"
        id="meta-note-info-body"
        class="section-body"
        data-testid="meta-note-info-body"
      >
        <NoteInfoSection
          :slug="postSlug"
          :license="license ?? null"
          :default-license="defaultLicense ?? null"
          :limited="es.limitedEditing.value"
          @rename-slug="onNoteInfoRenameSlug"
          @change-license="onNoteInfoChangeLicense"
          @delete="onNoteInfoDelete"
        />
      </div>
    </section>
  </aside>
</template>

<style scoped>
.meta-rail {
  width: 240px;
  flex-shrink: 0;
  background: var(--admin-surface);
  border-left: 1px solid var(--admin-border);
  display: flex;
  flex-direction: column;
  overflow-y: auto;
  font-family: 'Inter', system-ui, -apple-system, 'Segoe UI', Roboto, sans-serif;
}

.meta-section {
  border-bottom: 1px solid var(--admin-border);
}
.meta-section:last-child {
  border-bottom: none;
}

/* Section header — matches OutlinePanel's header style */
.section-hdr {
  width: 100%;
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 11px 14px 8px;
  font-family: 'JetBrains Mono', ui-monospace, monospace;
  font-size: 10px;
  font-weight: 600;
  letter-spacing: 0.12em;
  text-transform: uppercase;
  color: var(--admin-muted);
  background: transparent;
  border: none;
  cursor: pointer;
  text-align: left;
  transition: color 0.1s;
}
.section-hdr:hover {
  color: var(--admin-fg);
}

.chevron {
  font-size: 11px;
  color: var(--admin-muted);
  transition: transform 0.15s;
  flex-shrink: 0;
}
.chevron-closed {
  transform: rotate(-90deg);
}

.count {
  margin-left: auto;
  color: var(--admin-muted);
  font-weight: 500;
  font-size: 10px;
  padding: 1px 6px;
  border-radius: 8px;
  background: var(--admin-border);
  font-family: inherit;
}

/* OutlinePanel renders its own chrome; remove its fixed width
   and border-left so it flows inside the meta rail sections. */
.section-body :deep(.outline-panel) {
  width: 100%;
  border-left: none;
  border-right: none;
}
</style>
