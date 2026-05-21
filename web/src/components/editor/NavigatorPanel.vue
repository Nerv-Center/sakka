<script setup lang="ts">
import { ref, computed, watch } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { useSpaceNotesCache } from '@/composables/useSpaceNotesCache'
import { useEditorState } from '@/composables/useEditorState'
import { useTemplates } from '@/composables/useTemplates'
import { listCategories, createCategory } from '@/api/client'
import type { CategoryInfo, PostLight } from '@/api/types'
import { noteRoute } from '@/utils/note-paths'
import { STORAGE_KEYS } from '@/utils/storage-keys'
import { rankPosts } from '@/utils/rank-posts'
import { todayDateSlug } from '@/utils/daily-note'
import TemplatePickerModal from './TemplatePickerModal.vue'

const props = defineProps<{
  spaceSlug: string
  currentSlug?: string
  /**
   * External search seed. When set (e.g. from a tag-click on NoteHead), the
   * local search field is populated with this value. One-way seeding only —
   * the user can continue typing freely after it is applied.
   */
  searchQuery?: string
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
    router.push(noteRoute(props.spaceSlug, category, slug))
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
  // Pass the template body via sessionStorage so EditorPage can pick it up.
  // This avoids coupling NavigatorPanel to EditorPage's internals.
  if (body) {
    const key = `sakka:template-body:${props.spaceSlug}/${route.category}/${route.slug}`
    sessionStorage.setItem(key, body)
  }
  router.push(noteRoute(props.spaceSlug, route.category, route.slug))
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

// Filtered list when searching (ranked by relevance via shared rankPosts utility)
// When searching by #tag: strip the '#' prefix and match against title/slug —
// PostLight does not carry tags yet, so this is an approximation.
// TODO: improve once the backend includes tags on PostLight.
const filteredNotes = computed(() => {
  const q = search.value.trim()
  if (!q) return []
  // Tag search (#tag): strip the # and search title+slug — imperfect fallback
  // until PostLight carries tags (backend enhancement needed).
  const needle = q.startsWith('#') ? q.slice(1) : q
  return rankPosts(cache.notes.value, needle).slice(0, 30)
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
      <div v-if="filteredNotes.length === 0" class="nav-empty" data-testid="nav-no-matches">{{ t('navigator.noMatches') }}</div>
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
          <div v-if="recentNotes.length === 0" class="nav-empty" data-testid="nav-recent-empty">{{ t('navigator.empty') }}</div>
        </template>
      </section>

      <!-- Categories -->
      <section class="nav-section">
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
  color: var(--admin-accent);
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
.nav-empty {
  font-size: 11px;
  color: var(--admin-muted);
  font-style: italic;
  padding: 4px 14px 8px 22px;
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
</style>
