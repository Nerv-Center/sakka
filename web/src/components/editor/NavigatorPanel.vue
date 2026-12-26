<script setup lang="ts">
import { ref, reactive, computed, watch, defineComponent, h, type Component } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { useSpaceNotesCache } from '@/composables/useSpaceNotesCache'
import { useEditorState } from '@/composables/useEditorState'
import { useTemplates } from '@/composables/useTemplates'
import { useWikiHierarchy, type WikiTreeNode } from '@/composables/useWikiHierarchy'
import { useTreeDragDrop, type DragKey } from '@/composables/useTreeDragDrop'
import { listCategories, createCategory, updatePost } from '@/api/client'
import type { CategoryInfo, PostLight } from '@/api/types'
import { newNoteRoute, noteRoute } from '@/utils/note-paths'
import { STORAGE_KEYS } from '@/utils/storage-keys'
import { rankPosts, rankPostsByTag } from '@/utils/rank-posts'
import { todayDateSlug } from '@/utils/daily-note'
import TemplatePickerModal from './TemplatePickerModal.vue'
import EmptyState from '@/components/ui/EmptyState.vue'

const props = defineProps<{
  spaceSlug: string
  currentSlug?: string
  /**
   * External search seed. When set (e.g. from a tag-click on NoteHead), the
   * local search field is populated with this value. One-way seeding only —
   * the user can continue typing freely after it is applied.
   */
  searchQuery?: string
  /**
   * Display mode. `'flat'` (default) shows the Categories section — the
   * traditional notes-app navigation. `'tree'` hides Categories and renders
   * a recursive hierarchical tree built from useWikiHierarchy, which is the
   * primary nav axis for wiki spaces where pages naturally form a hierarchy.
   * Recent + Tags render in both modes — they are orthogonal to hierarchy.
   */
  mode?: 'flat' | 'tree'
}>()

const router = useRouter()
const { t } = useI18n()
const { allSpaces } = useEditorState()

const spaceSlugRef = computed(() => props.spaceSlug)
const cache = useSpaceNotesCache(spaceSlugRef)

// ── Templates ─────────────────────────────────────────────────────────────────
const { templates, loaded: templatesLoaded, refresh: refreshTemplates } = useTemplates(spaceSlugRef)

// Load templates once on mount / space change so the picker is ready
watch(spaceSlugRef, () => refreshTemplates(), { immediate: true })

// Template picker state
const showTemplatePicker = ref(false)
/** Body to inject when the picker resolves. Null means not pending. */
const pendingPickerRoute = ref<{ category: string; slug: string } | null>(null)

async function ensureCategoryExists(categorySlug: string, categoryName: string): Promise<void> {
  // Check if the category already exists in the loaded list
  const exists = categories.value.some(c => c.slug === categorySlug)
  if (exists) return
  try {
    await createCategory(props.spaceSlug, { name: categoryName })
    // Reload category list so subsequent saves don't re-create it
    categories.value = await listCategories(props.spaceSlug)
  } catch {
    // If it already exists server-side (race), that's fine
  }
}

/**
 * Open the route, optionally showing the template picker first.
 * - If templates are not loaded yet, route directly (no picker).
 * - If the template list is empty, route directly (no picker).
 * - If templates are available, show the picker and wait for selection.
 */
function openWithOptionalPicker(category: string, slug: string) {
  if (!templatesLoaded.value || templates.value.length === 0) {
    router.push(newNoteRoute(props.spaceSlug, category, slug))
    return
  }
  pendingPickerRoute.value = { category, slug }
  showTemplatePicker.value = true
}

function onPickerSelect(body: string) {
  showTemplatePicker.value = false
  const route = pendingPickerRoute.value
  pendingPickerRoute.value = null
  if (!route) return
  // Pass the template body via sessionStorage; usePostEditor reads it when the
  // note opens. This avoids coupling NavigatorPanel to the editor's internals.
  if (body) {
    const key = `sakka:template-body:${props.spaceSlug}/${route.category}/${route.slug}`
    sessionStorage.setItem(key, body)
  }
  router.push(newNoteRoute(props.spaceSlug, route.category, route.slug))
}

function onPickerClose() {
  showTemplatePicker.value = false
  pendingPickerRoute.value = null
}

// ── Today's note ──────────────────────────────────────────────────────────────
const DAILY_CATEGORY_SLUG = 'daily'
const DAILY_CATEGORY_NAME = 'Daily'

async function goTodayNote() {
  const slug = todayDateSlug()
  await ensureCategoryExists(DAILY_CATEGORY_SLUG, DAILY_CATEGORY_NAME)
  openWithOptionalPicker(DAILY_CATEGORY_SLUG, slug)
}

const spaceName = computed(() => {
  const s = allSpaces.value.find(x => x.slug === props.spaceSlug)
  return s?.name ?? props.spaceSlug
})

// Refresh on mount + when space changes
watch(spaceSlugRef, () => cache.refresh(), { immediate: true })

// Categories
const categories = ref<CategoryInfo[]>([])
async function loadCategories() {
  if (!props.spaceSlug) return
  try {
    categories.value = await listCategories(props.spaceSlug)
  } catch (e) {
    console.warn('[notes] failed to load categories:', e)
  }
}
watch(spaceSlugRef, loadCategories, { immediate: true })

// Search — seeded from external searchQuery prop (one-way), user-editable after
const search = ref(props.searchQuery ?? '')
watch(() => props.searchQuery, (q) => {
  if (q !== undefined) search.value = q
})

const isFiltering = computed(() => search.value.trim().length > 0)

// Filtered list when searching. `#tag` queries match against PostLight.tags
// via rankPostsByTag; everything else ranks against title + slug.
const filteredNotes = computed(() => {
  const q = search.value.trim()
  if (!q) return []
  if (q.startsWith('#')) {
    return rankPostsByTag(cache.notes.value, q.slice(1)).slice(0, 30)
  }
  return rankPosts(cache.notes.value, q).slice(0, 30)
})

// Recent (top 12, sorted by updated_at desc — cache already returns this order)
const recentNotes = computed(() => cache.notes.value.slice(0, 12))

// Notes by category — computed Map to avoid O(N×C) per-render filter calls
const notesByCategory = computed<Map<string, PostLight[]>>(() => {
  const m = new Map<string, PostLight[]>()
  for (const n of cache.notes.value) {
    const list = m.get(n.category_slug)
    if (list) list.push(n)
    else m.set(n.category_slug, [n])
  }
  return m
})

// Tag counts derived from this space's notes (cache is space-scoped). The
// tag namespace itself is still global (a #rust tag means the same tag across
// spaces), but the view here only surfaces tags actually used in THIS space.
const TAG_LIMIT = 20
const tagCounts = computed<{ name: string; count: number }[]>(() => {
  const counts = new Map<string, number>()
  for (const n of cache.notes.value) {
    // Defensive: backend may transitionally omit `tags` (older builds or
    // race during a Rust hot-rebuild); treat as empty if absent.
    for (const tag of n.tags ?? []) {
      counts.set(tag, (counts.get(tag) ?? 0) + 1)
    }
  }
  return [...counts.entries()]
    .map(([name, count]) => ({ name, count }))
    .sort((a, b) => b.count - a.count || a.name.localeCompare(b.name))
    .slice(0, TAG_LIMIT)
})

// Section open/close state (localStorage)
const SECTION_KEYS = ['recent', 'categories', 'tags'] as const
type SectionKey = typeof SECTION_KEYS[number]

function loadOpen(): Partial<Record<SectionKey, boolean>> {
  try {
    const raw = JSON.parse(localStorage.getItem(STORAGE_KEYS.NAVIGATOR_SECTIONS) ?? '{}') as Record<string, unknown>
    const out: Partial<Record<SectionKey, boolean>> = {}
    for (const k of SECTION_KEYS) {
      if (typeof raw[k] === 'boolean') out[k] = raw[k] as boolean
    }
    return out
  } catch { return {} }
}

const sectionOpen = ref<Record<SectionKey, boolean>>({
  ...(Object.fromEntries(SECTION_KEYS.map(k => [k, true])) as Record<SectionKey, boolean>),
  ...loadOpen(),
})

function toggleSection(key: SectionKey) {
  sectionOpen.value[key] = !sectionOpen.value[key]
  localStorage.setItem(STORAGE_KEYS.NAVIGATOR_SECTIONS, JSON.stringify(sectionOpen.value))
}

// Expanded categories (within Categories section)
const expandedCategories = ref<Set<string>>(new Set())
function toggleCategory(slug: string) {
  if (expandedCategories.value.has(slug)) expandedCategories.value.delete(slug)
  else expandedCategories.value.add(slug)
}

function gotoNote(n: PostLight) {
  router.push(noteRoute(props.spaceSlug, n.category_slug, n.slug))
}

// ── Tree mode (wiki spaces) ───────────────────────────────────────────────────
// Hierarchical view derived from useWikiHierarchy. Per-node open/closed state
// is keyed by slug and persisted per space so collapses survive navigation.
const { tree: wikiTree } = useWikiHierarchy(spaceSlugRef)

// Reparent flow: optimistic in-place mutation + PATCH + revert on error.
const reparentError = ref<string | null>(null)

async function applyReparent(
  target: DragKey | null,
  dragged: DragKey,
): Promise<void> {
  // Requires: cache.notes items are reactive proxies (see useSpaceNotesCache).
  // Mutating `node.parent_*` below triggers useWikiHierarchy.tree to recompute.
  const node = cache.notes.value.find(n =>
    n.category_slug === dragged.category && n.slug === dragged.slug)
  if (!node) return

  const prev = {
    parent_category: node.parent_category,
    parent_slug:     node.parent_slug,
  }
  const next = {
    parent_category: target?.category ?? null,
    parent_slug:     target?.slug ?? null,
  }

  // Drop onto current parent is a no-op — skip the PATCH entirely.
  if (prev.parent_category === next.parent_category &&
      prev.parent_slug === next.parent_slug) {
    return
  }

  // Optimistic in-place mutation — useWikiHierarchy.tree recomputes via Vue's
  // reactivity since `node` is the same PostLight object inside cache.notes.value.
  node.parent_category = next.parent_category
  node.parent_slug     = next.parent_slug
  reparentError.value = null

  try {
    await updatePost(props.spaceSlug, dragged.category, dragged.slug, {
      // "" clears the parent on promote-to-root; the endpoint treats an absent
      // field as no-change, so a null here would leave the page un-rooted.
      parent_category: next.parent_category ?? '',
      parent_slug:     next.parent_slug ?? '',
    })
    await cache.refresh(true)
  } catch (e) {
    // Revert.
    node.parent_category = prev.parent_category
    node.parent_slug     = prev.parent_slug
    const msg = e instanceof Error ? e.message : String(e)
    reparentError.value = t('navigator.tree.reparentFailed', { reason: msg })
  }
}

const dragDrop = useTreeDragDrop(cache.notes, applyReparent)

const TREE_OPEN_KEY = computed(() => `sakka-nav-tree-open:${props.spaceSlug}`)

function loadTreeOpen(): Record<string, boolean> {
  try {
    const raw = JSON.parse(localStorage.getItem(TREE_OPEN_KEY.value) || '{}') as Record<string, unknown>
    const out: Record<string, boolean> = {}
    for (const [k, v] of Object.entries(raw)) {
      if (typeof v === 'boolean') out[k] = v
    }
    return out
  } catch { return {} }
}

const treeOpen = reactive<Record<string, boolean>>(loadTreeOpen())

// Reset treeOpen when the space changes. Without this, the reactive map
// initialised at setup time would persist the previous space's open-state
// into the new space — the next toggle would then write polluted keys into
// the new space's localStorage entry. Matches the pattern used for
// cache.refresh / refreshTemplates / loadCategories above.
watch(spaceSlugRef, () => {
  // delete-and-reassign preserves the reactive object identity so any
  // bindings (e.g. TreeNode props) keep tracking the same object.
  for (const k of Object.keys(treeOpen)) delete treeOpen[k]
  Object.assign(treeOpen, loadTreeOpen())
})

function toggleTreeNode(slug: string) {
  treeOpen[slug] = !isTreeNodeOpen(slug)
  try { localStorage.setItem(TREE_OPEN_KEY.value, JSON.stringify(treeOpen)) } catch { /* storage unavailable — state lives in memory only */ }
}

function isTreeNodeOpen(slug: string): boolean {
  // Default: open. User toggle persists either direction.
  return treeOpen[slug] !== false
}

function onTreeNodeSelect(node: WikiTreeNode) {
  // Re-use the existing navigation flow rather than emitting; matches every
  // other click handler in this panel and keeps router state ownership local.
  gotoNote(node.post)
}

// Local recursive component for tree rendering. Defined via h() so it can
// reference itself recursively without a SFC file or registration boilerplate.
const TreeNode: Component = defineComponent({
  name: 'TreeNode',
  props: {
    node:        { type: Object as () => WikiTreeNode, required: true },
    currentSlug: { type: String, default: '' },
    isOpen:      { type: Function as unknown as () => (slug: string) => boolean, required: true },
    toggle:      { type: Function as unknown as () => (slug: string) => void, required: true },
    onSelect:    { type: Function as unknown as () => (n: WikiTreeNode) => void, required: true },

    // Drag-and-drop props.
    dragSource:  { type: Object as () => DragKey | null, default: null },
    hoverTarget: { type: [Object, String] as unknown as () => DragKey | 'top-level' | null, default: null },
    onDragStart: { type: Function as unknown as () => (e: DragEvent, post: PostLight) => void, required: true },
    onDragOver:  { type: Function as unknown as () => (e: DragEvent, target: DragKey | 'top-level') => void, required: true },
    onDragLeave: { type: Function as unknown as () => (target: DragKey | 'top-level') => void, required: true },
    onDrop:      { type: Function as unknown as () => (e: DragEvent, target: DragKey | 'top-level') => Promise<void>, required: true },
    onDragEnd:   { type: Function as unknown as () => () => void, required: true },
  },
  setup(p) {
    return () => {
      const hasChildren = p.node.children.length > 0
      const open = p.isOpen(p.node.post.slug)
      const isCurrent = p.node.post.slug === p.currentSlug

      // Drag-state derived classes.
      const isDragSource = p.dragSource &&
        p.dragSource.slug === p.node.post.slug &&
        p.dragSource.category === p.node.post.category_slug
      const isDropTarget = p.hoverTarget &&
        typeof p.hoverTarget === 'object' &&
        p.hoverTarget.slug === p.node.post.slug &&
        p.hoverTarget.category === p.node.post.category_slug

      const liKey: DragKey = { category: p.node.post.category_slug, slug: p.node.post.slug }

      return h('li', {
        'data-testid': `nav-tree-node-${p.node.post.slug}`,
        class: ['nav-tree-li', {
          'is-drag-source': isDragSource,
          'is-drop-target': isDropTarget,
        }],
        draggable: true,
        onDragstart: (e: DragEvent) => p.onDragStart(e, p.node.post),
        onDragover:  (e: DragEvent) => p.onDragOver(e, liKey),
        onDragleave: () => p.onDragLeave(liKey),
        onDrop:      (e: DragEvent) => p.onDrop(e, liKey),
        onDragend:   () => p.onDragEnd(),
      }, [
        h('div', { class: ['nav-tree-row', isCurrent && 'is-current'] }, [
          hasChildren
            ? h('button', {
                class: 'nav-tree-toggle',
                'data-testid': `nav-tree-toggle-${p.node.post.slug}`,
                onClick: () => p.toggle(p.node.post.slug),
              }, open ? '▼' : '►')
            : h('span', { class: 'nav-tree-leaf-dot' }),
          h('button', {
            class: 'nav-tree-label',
            onClick: () => p.onSelect(p.node),
          }, p.node.post.title || p.node.post.slug),
        ]),
        hasChildren && open
          ? h('ul', { class: 'nav-tree-children' },
              p.node.children.map(child =>
                h(TreeNode as unknown as object, {
                  key: `${child.post.category_slug}/${child.post.slug}`,
                  node: child,
                  currentSlug: p.currentSlug,
                  isOpen: p.isOpen,
                  toggle: p.toggle,
                  onSelect: p.onSelect,
                  // Pass drag props through to recursive children.
                  dragSource: p.dragSource,
                  hoverTarget: p.hoverTarget,
                  onDragStart: p.onDragStart,
                  onDragOver: p.onDragOver,
                  onDragLeave: p.onDragLeave,
                  onDrop: p.onDrop,
                  onDragEnd: p.onDragEnd,
                }),
              ),
            )
          : null,
      ])
    }
  },
})
</script>

<template>
  <nav class="navigator" :aria-label="t('navigator.label')">
    <!-- Header -->
    <header class="nav-header">
      <span class="nav-title">{{ spaceName }}</span>
      <span class="nav-count">{{ t('navigator.noteCount', { n: cache.notes.value.length }) }}</span>
    </header>

    <!-- Today's note shortcut -->
    <div class="nav-today">
      <button
        class="nav-today-btn"
        data-testid="nav-today-note"
        @click="goTodayNote"
      >
        <span class="i-carbon-calendar" />
        <span>{{ t('navigator.todaysNote') }}</span>
      </button>
    </div>

    <!-- Search -->
    <div class="nav-search">
      <input
        type="search"
        v-model="search"
        :placeholder="t('navigator.searchPlaceholder')"
        @keydown.escape="search = ''"
        data-testid="nav-search-input"
      />
    </div>

    <!-- Template picker modal -->
    <TemplatePickerModal
      v-if="showTemplatePicker"
      :templates="templates"
      @select="onPickerSelect"
      @close="onPickerClose"
    />

    <!-- Filtered results when searching -->
    <div v-if="isFiltering" class="nav-section" data-testid="nav-results">
      <div class="nav-section-header">{{ t('navigator.results', { n: filteredNotes.length }) }}</div>
      <button
        v-for="n in filteredNotes" :key="n.slug"
        class="nav-item"
        :class="{ active: n.slug === currentSlug }"
        :data-testid="`nav-item-${n.slug}`"
        @click="gotoNote(n)"
      >
        <span class="nav-item-title">{{ n.title }}</span>
        <span class="nav-item-slug">{{ n.slug }}</span>
      </button>
      <EmptyState v-if="filteredNotes.length === 0" compact data-testid="nav-no-matches">{{ t('navigator.noMatches') }}</EmptyState>
    </div>

    <!-- Sections (only when not searching) -->
    <template v-else>
      <!-- Recent -->
      <section class="nav-section">
        <button class="nav-section-header" @click="toggleSection('recent')" data-testid="nav-section-recent">
          <span class="chevron" :class="{ open: sectionOpen.recent }">&#9658;</span>
          <span>{{ t('navigator.recent') }}</span>
        </button>
        <template v-if="sectionOpen.recent">
          <button
            v-for="n in recentNotes" :key="n.slug"
            class="nav-item"
            :class="{ active: n.slug === currentSlug }"
            :data-testid="`nav-item-${n.slug}`"
            @click="gotoNote(n)"
          >
            <span class="nav-item-title">{{ n.title || n.slug }}</span>
          </button>
          <EmptyState v-if="recentNotes.length === 0" compact data-testid="nav-recent-empty">{{ t('navigator.empty') }}</EmptyState>
        </template>
      </section>

      <!-- Tree (wiki spaces only — replaces Categories as the primary nav axis) -->
      <section v-if="props.mode === 'tree'" class="nav-section" data-testid="nav-section-tree">
        <div class="nav-section-header nav-section-header-static">
          <span>{{ t('navigator.pages') }}</span>
        </div>
        <div
          v-if="reparentError"
          class="nav-tree-error"
          data-testid="nav-tree-reparent-error"
          @click="reparentError = null"
        >
          {{ reparentError }}
        </div>
        <ul class="nav-tree">
          <li
            v-if="dragDrop.dragSource.value"
            class="nav-tree-toplevel-zone"
            :class="{ 'is-drop-target': dragDrop.hoverTarget.value === 'top-level' }"
            data-testid="nav-tree-toplevel-zone"
            @dragover.prevent="dragDrop.onDragOver($event, 'top-level')"
            @dragleave="dragDrop.onDragLeave('top-level')"
            @drop="dragDrop.onDrop($event, 'top-level')"
          >
            <span class="toplevel-label">{{ t('navigator.tree.dropToTopLevel') }}</span>
          </li>
          <TreeNode
            v-for="node in wikiTree"
            :key="`${node.post.category_slug}/${node.post.slug}`"
            :node="node"
            :current-slug="props.currentSlug ?? ''"
            :is-open="isTreeNodeOpen"
            :toggle="toggleTreeNode"
            :on-select="onTreeNodeSelect"
            :drag-source="dragDrop.dragSource.value"
            :hover-target="dragDrop.hoverTarget.value"
            :on-drag-start="dragDrop.onDragStart"
            :on-drag-over="dragDrop.onDragOver"
            :on-drag-leave="dragDrop.onDragLeave"
            :on-drop="dragDrop.onDrop"
            :on-drag-end="dragDrop.onDragEnd"
          />
        </ul>
      </section>

      <!-- Categories (hidden in tree mode — hierarchy supersedes categorisation) -->
      <section v-if="props.mode !== 'tree'" class="nav-section">
        <button class="nav-section-header" @click="toggleSection('categories')" data-testid="nav-section-categories">
          <span class="chevron" :class="{ open: sectionOpen.categories }">&#9658;</span>
          <span>{{ t('navigator.categories') }}</span>
        </button>
        <template v-if="sectionOpen.categories">
          <template v-for="cat in categories" :key="cat.slug">
            <button
              class="nav-item nav-category"
              :data-testid="`nav-category-${cat.slug}`"
              @click="toggleCategory(cat.slug)"
            >
              <span class="chevron" :class="{ open: expandedCategories.has(cat.slug) }">&#9658;</span>
              <span>{{ cat.name }}</span>
              <span class="nav-count-pill">{{ cat.post_count }}</span>
            </button>
            <template v-if="expandedCategories.has(cat.slug)">
              <button
                v-for="n in notesByCategory.get(cat.slug) ?? []" :key="n.slug"
                class="nav-item nav-item-nested"
                :class="{ active: n.slug === currentSlug }"
                :data-testid="`nav-item-${n.slug}`"
                @click="gotoNote(n)"
              >
                <span class="nav-item-title">{{ n.title || n.slug }}</span>
              </button>
            </template>
          </template>
        </template>
      </section>

      <!-- Tags scoped to this space's notes -->
      <section v-if="tagCounts.length > 0" class="nav-section">
        <button class="nav-section-header" @click="toggleSection('tags')" data-testid="nav-section-tags">
          <span class="chevron" :class="{ open: sectionOpen.tags }">&#9658;</span>
          <span>{{ t('navigator.tags') }}</span>
        </button>
        <template v-if="sectionOpen.tags">
          <button
            v-for="tag in tagCounts" :key="tag.name"
            class="nav-tag-row"
            :data-testid="`nav-tag-${tag.name}`"
            @click="search = `#${tag.name}`"
          >
            <span class="nav-tag-name">#{{ tag.name }}</span>
            <span class="nav-count-pill">{{ tag.count }}</span>
          </button>
        </template>
      </section>
    </template>
  </nav>
</template>

<style scoped>
.navigator {
  display: flex; flex-direction: column;
  height: 100%; min-height: 0;
  background: var(--admin-surface);
  font-family: ui-sans-serif, system-ui, sans-serif;
  font-size: 12px;
  color: var(--admin-fg);
  overflow-y: auto;
}
.nav-header {
  padding: 11px 14px 8px;
  display: flex; align-items: baseline; gap: 8px;
  border-bottom: 1px solid var(--admin-border);
  flex-shrink: 0;
}
.nav-title {
  font-weight: 600;
  letter-spacing: -0.005em;
  color: var(--admin-fg);
}
.nav-count {
  font-size: 11px;
  color: var(--admin-muted);
  margin-left: auto;
}
.nav-today {
  padding: 6px 8px;
  border-bottom: 1px solid var(--admin-border);
  flex-shrink: 0;
}
.nav-today-btn {
  display: flex;
  align-items: center;
  gap: 6px;
  width: 100%;
  background: transparent;
  border: none;
  border-radius: 5px;
  padding: 5px 8px;
  font-size: 12px;
  font-weight: 500;
  color: var(--admin-fg);
  cursor: pointer;
  transition: background 0.1s;
}
.nav-today-btn:hover {
  background: var(--admin-accent-soft);
}
.nav-today-btn [class^="i-carbon-"] {
  font-size: 13px;
  color: var(--admin-accent);
  flex-shrink: 0;
}

.nav-search {
  padding: 8px 12px;
  border-bottom: 1px solid var(--admin-border);
  flex-shrink: 0;
}
.nav-search input {
  width: 100%;
  background: var(--admin-bg);
  border: 1px solid var(--admin-border);
  border-radius: 5px;
  padding: 4px 8px;
  font-size: 12px;
  color: var(--admin-fg);
  outline: none;
}
.nav-search input:focus { border-color: var(--admin-accent); }

.nav-section {
  flex-shrink: 0;
  border-bottom: 1px solid var(--admin-border);
}
.nav-section:last-child { border-bottom: none; }
.nav-section-header {
  display: flex; align-items: center; gap: 6px;
  width: 100%;
  background: transparent;
  border: none;
  text-align: left;
  cursor: pointer;
  font-size: 10.5px;
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.06em;
  color: var(--admin-muted);
  padding: 10px 14px 4px;
}
.nav-section-header:hover { color: var(--admin-fg); }

.chevron {
  display: inline-block;
  width: 10px;
  font-size: 9px;
  color: var(--admin-muted);
  transition: transform 0.15s;
}
.chevron.open { transform: rotate(90deg); }

.nav-item {
  display: flex; align-items: center; gap: 6px;
  width: 100%;
  background: transparent;
  border: none;
  text-align: left;
  cursor: pointer;
  padding: 4px 14px 4px 22px;
  font-size: 12px;
  color: var(--admin-muted);
  border-left: 2px solid transparent;
  line-height: 1.45;
}
.nav-item:hover {
  background: var(--admin-accent-soft);
  color: var(--admin-fg);
}
.nav-item.active {
  background: var(--admin-accent-soft);
  color: var(--admin-accent-text);
  border-left-color: var(--admin-accent);
  font-weight: 500;
}
.nav-item-title {
  flex: 1;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.nav-item-slug {
  font-size: 10.5px;
  color: var(--admin-muted);
  font-family: 'JetBrains Mono', ui-monospace, monospace;
}
.nav-item-nested {
  padding-left: 36px;
  font-size: 11.5px;
}
.nav-category .chevron {
  margin-right: 0;
}
.nav-count-pill {
  margin-left: auto;
  font-size: 10px;
  color: var(--admin-muted);
  padding: 1px 6px;
  border-radius: 8px;
  background: var(--admin-bg);
}
.nav-tag-row {
  /* Button reset — the row is a <button> for keyboard/a11y but visually a row. */
  background: transparent;
  border: none;
  text-align: left;
  width: 100%;
  font: inherit;
  padding: 3px 14px 3px 22px;
  font-size: 11.5px;
  color: var(--admin-muted);
  cursor: pointer;
  display: flex; align-items: center;
}
.nav-tag-row:hover { background: var(--admin-accent-soft); color: var(--admin-fg); }
.nav-tag-name { flex: 1; }

/* Tree mode (wiki spaces) — recursive nested list. Mirrors the visual
   language of nav-item / nav-section but uses <ul> for tree semantics. */
.nav-section-header-static {
  /* Header cell for the tree section: same look as nav-section-header but
     not a button — the tree itself is always shown, so no collapse toggle. */
  display: flex; align-items: center;
  padding: 10px 14px 4px;
  font-size: 10.5px;
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.06em;
  color: var(--admin-muted);
}
.nav-tree {
  list-style: none;
  padding: 0 0 8px 0;
  margin: 0;
}
/* The rows are built with h(), so they do not get this component's scope. */
.nav-tree :deep(.nav-tree-li) {
  padding: 0;
  cursor: grab;
}
.nav-tree :deep(.nav-tree-li.is-drag-source) {
  opacity: 0.4;
}
.nav-tree :deep(.nav-tree-li.is-drag-source),
.nav-tree :deep(.nav-tree-li.is-drop-target) {
  cursor: grabbing;
}
.nav-tree :deep(.nav-tree-li.is-drop-target > .nav-tree-row) {
  background: var(--admin-accent-soft);
  outline: 2px solid var(--admin-accent);
  outline-offset: -2px;
  border-radius: 4px;
}
.nav-tree :deep(.nav-tree-row) {
  display: flex;
  align-items: center;
  gap: 2px;
  padding: 2px 8px 2px 6px;
  border-left: 2px solid transparent;
  line-height: 1.45;
}
.nav-tree :deep(.nav-tree-row.is-current) {
  background: var(--admin-accent-soft);
  border-left-color: var(--admin-accent);
}
.nav-tree :deep(.nav-tree-row:hover) { background: var(--admin-accent-soft); }
.nav-tree :deep(.nav-tree-toggle) {
  background: transparent;
  border: none;
  cursor: pointer;
  padding: 0 2px;
  font: inherit;
  font-size: 9px;
  width: 14px;
  color: var(--admin-muted);
  text-align: center;
  flex-shrink: 0;
}
.nav-tree :deep(.nav-tree-toggle:hover) { color: var(--admin-fg); }
.nav-tree :deep(.nav-tree-label) {
  background: transparent;
  border: none;
  cursor: pointer;
  padding: 1px 4px;
  font: inherit;
  font-size: 12px;
  color: var(--admin-muted);
  text-align: left;
  flex: 1;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.nav-tree :deep(.nav-tree-label:hover) { color: var(--admin-fg); }
.nav-tree :deep(.nav-tree-row.is-current .nav-tree-label) {
  color: var(--admin-accent-text);
  font-weight: 500;
}
.nav-tree :deep(.nav-tree-leaf-dot) {
  display: inline-block;
  width: 14px;
  flex-shrink: 0;
}
.nav-tree :deep(.nav-tree-children) {
  list-style: none;
  padding-left: 14px;
  margin: 0;
}
.nav-tree-error {
  padding: 8px 12px;
  margin: 8px 0;
  background: var(--admin-danger-soft, rgba(220, 38, 38, 0.1));
  color: var(--admin-danger, rgb(220, 38, 38));
  border-radius: 4px;
  font-size: 0.85em;
  cursor: pointer;
}
.nav-tree-toplevel-zone {
  padding: 6px 12px;
  margin-bottom: 4px;
  border: 1px dashed var(--admin-muted);
  border-radius: 4px;
  text-align: center;
  font-size: 0.85em;
  color: var(--admin-muted);
  list-style: none;
}
.nav-tree-toplevel-zone.is-drop-target {
  background: var(--admin-accent-soft);
  border-color: var(--admin-accent);
  color: var(--admin-accent-text);
}
.toplevel-label {
  pointer-events: none;  /* let drops register on the parent <li> */
}
</style>
