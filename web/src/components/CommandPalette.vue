<script setup lang="ts">
import { ref, computed, watch, nextTick, onMounted } from 'vue'
import { useRouter, useRoute } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { useAuth } from '@/composables/useAuth'
import { listPostsLight, getMySpacePermission } from '@/api/client'
import { rankPosts, rankPostsByTag } from '@/utils/rank-posts'
import { noteRoute } from '@/utils/note-paths'
import { todayDateSlug } from '@/utils/daily-note'
import { STORAGE_KEYS } from '@/utils/storage-keys'
import type { PostEntry, PostLight, SpaceInfo } from '@/api/types'

const props = defineProps<{
  posts: PostEntry[]
  spaces: SpaceInfo[]
}>()

const emit = defineEmits<{ close: [] }>()

const router = useRouter()
const route = useRoute()
const { t } = useI18n()
const { isAdmin } = useAuth()
const query = ref('')
const selectedIndex = ref(0)
const inputRef = ref<HTMLInputElement | null>(null)

// ── Universal content index ──────────────────────────────────────────────────

/** Known space kinds — anything else is treated as 'blog' */
type SpaceKind = 'notes' | 'blog' | 'wiki'
const KNOWN_KINDS: SpaceKind[] = ['notes', 'blog', 'wiki']

function normalizeKind(raw: string): SpaceKind {
  return (KNOWN_KINDS as string[]).includes(raw) ? (raw as SpaceKind) : 'blog'
}

interface PaletteNote extends PostLight {
  spaceSlug: string
  spaceName: string
  spaceType: SpaceKind
}

const allNotes = ref<PaletteNote[]>([])
const notesLoading = ref(false)

/** Set of notes-space slugs where the caller has author+ write role.
 *  Populated in parallel with indexAllNotes() to filter "New note in <space>"
 *  entries so users don't see create actions they cannot perform. */
const writableNotesSpaceSlugs = ref<Set<string>>(new Set())

/** ALL spaces (not just notes). Defensive: only recognized kinds are indexed. */
const indexableSpaces = computed(() =>
  props.spaces.filter(s => (KNOWN_KINDS as string[]).includes(s.space_type)),
)

/** Notes-only spaces kept for the Today's note / New note commands. */
const notesSpaces = computed(() =>
  props.spaces.filter(s => s.space_type === 'notes'),
)

async function indexAllNotes() {
  if (notesLoading.value) return
  notesLoading.value = true
  try {
    const results = await Promise.allSettled(
      indexableSpaces.value.map(s =>
        listPostsLight(s.slug, { limit: 100 }).then(notes =>
          notes.map((n): PaletteNote => ({
            ...n,
            spaceSlug: s.slug,
            spaceName: s.name,
            spaceType: normalizeKind(s.space_type),
          })),
        ),
      ),
    )
    const flattened: PaletteNote[] = []
    for (const r of results) {
      if (r.status === 'fulfilled') flattened.push(...r.value)
    }
    flattened.sort((a, b) => b.updated_at - a.updated_at)
    allNotes.value = flattened
  } finally {
    notesLoading.value = false
  }
}

/** Fetch per-space write roles for all notes spaces in parallel.
 *  Cache hits (30 s TTL) make repeated palette opens cheap.
 *  On error the space is conservatively excluded from writable set. */
async function indexWritableNotesSpaces() {
  const slugs = notesSpaces.value.map(s => s.slug)
  if (slugs.length === 0) return
  const results = await Promise.allSettled(
    slugs.map(slug => getMySpacePermission(slug)),
  )
  const writable = new Set<string>()
  for (let i = 0; i < results.length; i++) {
    const r = results[i]
    if (r.status === 'fulfilled' && r.value.can_write) {
      writable.add(slugs[i])
    }
    // Rejected (404 on private space, 401, network error) → not writable
  }
  writableNotesSpaceSlugs.value = writable
}

// ── Current kind detection ───────────────────────────────────────────────────

/**
 * Detect the kind of the currently active space by looking up
 * route.params.space in the spaces prop. Returns null when not in a space
 * context (dashboard, settings, etc.) or when the space slug is unknown.
 */
const currentKind = computed((): SpaceKind | null => {
  const spaceParam = route.params.space
  if (!spaceParam || typeof spaceParam !== 'string') return null
  const match = props.spaces.find(s => s.slug === spaceParam)
  if (!match) return null
  return normalizeKind(match.space_type)
})

// ── Scope-lock ───────────────────────────────────────────────────────────────

function readScopeLock(): boolean {
  try {
    return localStorage.getItem(STORAGE_KEYS.PALETTE_SCOPE_LOCK) === 'true'
  } catch {
    return false
  }
}

const scopeLocked = ref<boolean>(readScopeLock())

function toggleScopeLock() {
  scopeLocked.value = !scopeLocked.value
  try {
    localStorage.setItem(STORAGE_KEYS.PALETTE_SCOPE_LOCK, String(scopeLocked.value))
  } catch {
    // storage unavailable — state lives in memory only
  }
}

// Refresh scope-lock from storage each time the palette opens (onMounted covers first open).
// The composable that opens the palette resets query each time, which is a natural hook;
// but since palette is kept in DOM, we rely on the onMounted call below.

const scopeLockLabel = computed((): string => {
  if (!currentKind.value) return t('palette.scopeLock.all')
  if (scopeLocked.value) {
    const key = currentKind.value as keyof typeof t
    return t(`palette.scopeLock.${currentKind.value}`)
  }
  return t('palette.scopeLock.all')
})

// ── Kind bonus for ranking ───────────────────────────────────────────────────

function kindBonus(n: PaletteNote): number {
  return currentKind.value !== null && n.spaceType === currentKind.value ? 10 : 0
}

/**
 * Apply kind-first ordering on top of an already-ranked list.
 * Within each kind-group (current vs other), existing relevance order is
 * preserved (stable partition via sort-by-boolean is stable in V8).
 */
function applyKindBoost(ranked: PaletteNote[]): PaletteNote[] {
  if (!currentKind.value) return ranked
  return [...ranked].sort((a, b) => kindBonus(b) - kindBonus(a))
}

// ── Palette item types ───────────────────────────────────────────────────────

interface PaletteItem {
  id: string
  label: string
  description?: string
  icon: string
  kindBadge?: string
  action: () => void
}

interface GroupedResult {
  label: string
  startIndex: number
  items: PaletteItem[]
}

// ── Command items ────────────────────────────────────────────────────────────

// ── Role-gated nav items ─────────────────────────────────────────────────────
//
// Each item declares whether it requires the system `admin` role. Non-admin
// users must not see shortcuts to admin-only pages (spaces, themes, settings)
// — clicking them would only result in a backend 403 and a confusing UX.
// The gating mirrors the `atoms.ts` `requiredRole` + `BundleLayout.vue`
// `userMeetsRole` logic, collapsed to the 2-tier system: admin | user.

interface NavItemDef {
  id: string
  label: string
  icon: string
  adminOnly: boolean
  action: () => void
}

const allNavItems = computed((): NavItemDef[] => [
  { id: 'nav-dashboard', label: t('palette.nav.dashboard'), icon: 'i-carbon-dashboard',   adminOnly: false, action: () => router.push('/dashboard') },
  { id: 'nav-posts',     label: t('palette.nav.posts'),     icon: 'i-carbon-document',    adminOnly: false, action: () => router.push('/posts') },
  { id: 'nav-media',     label: t('palette.nav.media'),     icon: 'i-carbon-image',       adminOnly: false, action: () => router.push('/media') },
  { id: 'nav-library',   label: t('palette.nav.library'),   icon: 'i-carbon-catalog',     adminOnly: false, action: () => router.push('/library') },
  { id: 'nav-spaces',    label: t('palette.nav.spaces'),    icon: 'i-carbon-categories',  adminOnly: true,  action: () => router.push('/spaces') },
  { id: 'nav-trash',     label: t('palette.nav.trash'),     icon: 'i-carbon-trash-can',   adminOnly: true,  action: () => router.push('/trash') },
  { id: 'nav-themes',    label: t('palette.nav.themes'),    icon: 'i-carbon-paint-brush', adminOnly: true,  action: () => router.push('/themes') },
  { id: 'nav-settings',  label: t('palette.nav.settings'),  icon: 'i-carbon-settings',    adminOnly: true,  action: () => router.push('/settings') },
  { id: 'nav-view-site', label: t('palette.nav.viewSite'),  icon: 'i-carbon-launch',      adminOnly: false, action: () => window.open('/', '_blank') },
])

const navItems = computed((): PaletteItem[] => {
  return allNavItems.value
    .filter(item => !item.adminOnly || isAdmin.value)
    .map(({ id, label, icon, action }) => ({ id, label, icon, action }))
})

const newNoteItems = computed((): PaletteItem[] =>
  notesSpaces.value
    .filter(s => writableNotesSpaceSlugs.value.has(s.slug))
    .map(s => ({
      id: `new-note-${s.slug}`,
      label: t('palette.newNoteIn', { name: s.name }),
      description: s.slug,
      icon: 'i-carbon-notebook',
      action: () => router.push(`/write/${s.slug}`),
    })),
)

const todaysNoteItems = computed((): PaletteItem[] =>
  notesSpaces.value.map(s => ({
    id: `todays-note-${s.slug}`,
    label: t('palette.todaysNoteIn', { name: s.name }),
    description: s.slug,
    icon: 'i-carbon-calendar',
    action: () => {
      router.push(noteRoute(s.slug, 'daily', todayDateSlug()))
      emit('close')
    },
  })),
)

// ── "Create new" suggestion items (shown when query has no exact match) ───────

const MAX_CREATE_SPACES = 2
const MAX_NOTES_RESULTS = 8
const MAX_NAV_RESULTS = 9   // full nav list is short

function kindBadgeLabel(spaceType: SpaceKind): string {
  return t(`palette.kindBadge.${spaceType}`)
}

function noteToItem(n: PaletteNote): PaletteItem {
  const categoryLabel = n.category_slug ? n.category_slug : ''
  return {
    id: `note-${n.spaceSlug}-${n.category_slug}-${n.slug}`,
    label: n.title || n.slug,
    description: categoryLabel ? `${n.spaceName} / ${categoryLabel}` : n.spaceName,
    icon: 'i-carbon-document',
    kindBadge: kindBadgeLabel(n.spaceType),
    action: () => {
      router.push(noteRoute(n.spaceSlug, n.category_slug, n.slug))
      emit('close')
    },
  }
}

// ── Grouped results computation ──────────────────────────────────────────────
//
// Note for future: `groupedResults` is accumulating multiple responsibilities:
// universal indexing + kind-first ranking + #tag prefix mode + scope-lock
// filtering + create-new-note generation + legacy posts-prop lookup. Each
// addition so far has fit as a sequential branch. If 2-3 more modes/prefixes
// land (e.g. '>command', ':graph', '[[note') this should be extracted into a
// small search-mode dispatcher so groupedResults becomes a thin dispatcher
// rather than a monolithic conditional chain.

const groupedResults = computed((): GroupedResult[] => {
  const q = query.value.trim()
  const qLower = q.toLowerCase()
  const results: GroupedResult[] = []
  let idx = 0

  if (!q) {
    // ── Empty query: show recent content + full nav ──────────────────────────

    // Apply scope-lock filter to the full sorted list
    const candidateNotes = scopeLocked.value && currentKind.value !== null
      ? allNotes.value.filter(n => n.spaceType === currentKind.value)
      : allNotes.value

    // Apply kind-boost to get current-kind first, then rest by recency
    const sortedNotes = currentKind.value && !scopeLocked.value
      ? applyKindBoost(candidateNotes)
      : candidateNotes

    const recentNotes = sortedNotes.slice(0, MAX_NOTES_RESULTS).map(noteToItem)
    if (recentNotes.length > 0) {
      results.push({ label: t('palette.groups.content'), startIndex: idx, items: recentNotes })
      idx += recentNotes.length
    }

    // Navigation commands
    const allNavItems = [...navItems.value, ...todaysNoteItems.value, ...newNoteItems.value]
    if (allNavItems.length) {
      results.push({ label: t('palette.groups.commands'), startIndex: idx, items: allNavItems })
      idx += allNavItems.length
    }

    return results
  }

  // ── With query: ranked content + filtered commands ───────────────────────

  // Prefix dispatch (single mode for now — `#tag`). When more prefixes land
  // (`>command`, `:graph`, `[[note`, etc.) extract a mode-router rather than
  // nesting more branches here.
  const isTagMode = q.startsWith('#')
  const tagQuery = isTagMode ? q.slice(1) : q

  // Apply scope-lock to universe before ranking
  const universe = scopeLocked.value && currentKind.value !== null
    ? allNotes.value.filter(n => n.spaceType === currentKind.value)
    : allNotes.value

  // Rank by tag when in tag mode, else by slug/title relevance.
  const rankedNotes = (isTagMode
    ? rankPostsByTag(universe, tagQuery)
    : rankPosts(universe, q)) as PaletteNote[]

  // Apply kind-first boost (no-op when scope-locked, since universe is already filtered)
  const boostedNotes = (isTagMode || scopeLocked.value)
    ? rankedNotes
    : applyKindBoost(rankedNotes)

  const matchedNotes = boostedNotes.slice(0, MAX_NOTES_RESULTS)

  if (matchedNotes.length > 0) {
    results.push({
      label: t('palette.groups.contentCount', { n: matchedNotes.length }),
      startIndex: idx,
      items: matchedNotes.map(noteToItem),
    })
    idx += matchedNotes.length
  }

  // In tag mode (`#tag`) commands/new-note rows aren't relevant — the user is
  // filtering by tag, return early with just the matched notes.
  if (isTagMode) return results

  // Commands: nav items filtered by substring
  const navFiltered = navItems.value
    .filter(item => item.label.toLowerCase().includes(qLower))
    .slice(0, MAX_NAV_RESULTS)

  // New-note items filtered by substring (space name or slug)
  const newNoteFiltered = newNoteItems.value.filter(
    item => item.label.toLowerCase().includes(qLower) || (item.description ?? '').toLowerCase().includes(qLower),
  )

  // Today's note items filtered by substring
  const todaysNoteFiltered = todaysNoteItems.value.filter(
    item => item.label.toLowerCase().includes(qLower) || (item.description ?? '').toLowerCase().includes(qLower),
  )

  const commandItems = [...navFiltered, ...todaysNoteFiltered, ...newNoteFiltered]

  // Also add "Create note '<query>' in <space>" entries for each writable notes
  // space (capped at MAX_CREATE_SPACES) — shown when no exact slug match.
  // Only shows spaces where the caller has author+ role (writableNotesSpaceSlugs).
  const hasExactSlugMatch = allNotes.value.some(n => n.slug === q.toLowerCase())
  if (!hasExactSlugMatch && notesSpaces.value.length > 0) {
    const createSpaces = notesSpaces.value
      .filter(s => writableNotesSpaceSlugs.value.has(s.slug))
      .slice(0, MAX_CREATE_SPACES)
    for (const s of createSpaces) {
      commandItems.push({
        id: `create-note-${s.slug}`,
        label: t('palette.createNoteIn', { query: q, name: s.name }),
        description: s.slug,
        icon: 'i-carbon-add',
        action: () => {
          router.push(`/write/${s.slug}`)
          emit('close')
        },
      })
    }
  }

  if (commandItems.length > 0) {
    results.push({
      label: t('palette.groups.commandsCount', { n: commandItems.length }),
      startIndex: idx,
      items: commandItems,
    })
    idx += commandItems.length
  }

  // Legacy: non-notes post search from the existing `posts` prop (for blog/wiki spaces)
  if (props.posts.length > 0) {
    const spaceTypeMap = new Map(props.spaces.map(s => [s.slug, s.space_type]))
    const typeConfig: Record<string, { label: string; icon: string }> = {
      wiki:  { label: t('palette.groups.wiki'),  icon: 'i-carbon-book' },
      notes: { label: t('palette.groups.notes'), icon: 'i-carbon-notebook' },
      blog:  { label: t('palette.groups.posts'), icon: 'i-carbon-document' },
    }
    const byType = new Map<string, PaletteItem[]>()
    for (const p of props.posts) {
      if (p.space && spaceTypeMap.get(p.space) === 'notes') continue // handled by content section
      const matchText = [p.title, p.slug, p.space, p.category, ...p.tags]
        .join(' ').toLowerCase()
      if (!matchText.includes(qLower)) continue
      const spaceType = spaceTypeMap.get(p.space) || 'blog'
      const cfg = typeConfig[spaceType] || typeConfig.blog
      const item: PaletteItem = {
        id: `post-${p.space}-${p.category}-${p.slug}`,
        label: p.title || p.slug,
        description: `${p.space} / ${p.category}`,
        icon: cfg.icon,
        action: () => router.push(`/editor/${p.space}/${p.category}/${p.slug}`),
      }
      const group = byType.get(spaceType) || []
      group.push(item)
      byType.set(spaceType, group)
    }
    for (const type of ['blog', 'wiki']) {
      const items = byType.get(type)
      if (items?.length) {
        const cfg = typeConfig[type] || typeConfig.blog
        results.push({ label: cfg.label, startIndex: idx, items })
        idx += items.length
      }
    }

    // Spaces match
    const spaceItems = props.spaces
      .filter(s =>
        s.name.toLowerCase().includes(qLower) ||
        s.slug.toLowerCase().includes(qLower),
      )
      .map(s => ({
        id: `space-${s.slug}`,
        label: s.name,
        description: s.slug,
        icon: 'i-carbon-categories',
        action: () => router.push(`/spaces/${s.slug}`),
      }))
    if (spaceItems.length) {
      results.push({ label: t('palette.groups.spaces'), startIndex: idx, items: spaceItems })
    }
  }

  return results
})

const flatItems = computed(() => groupedResults.value.flatMap(g => g.items))

watch(query, () => { selectedIndex.value = 0 })

function scrollSelected() {
  nextTick(() => {
    document.getElementById(`palette-item-${selectedIndex.value}`)
      ?.scrollIntoView({ block: 'nearest' })
  })
}

function handleKeydown(e: KeyboardEvent) {
  if (e.key === 'ArrowDown') {
    e.preventDefault()
    selectedIndex.value = Math.min(selectedIndex.value + 1, flatItems.value.length - 1)
    scrollSelected()
  } else if (e.key === 'ArrowUp') {
    e.preventDefault()
    selectedIndex.value = Math.max(selectedIndex.value - 1, 0)
    scrollSelected()
  } else if (e.key === 'Enter') {
    e.preventDefault()
    const item = flatItems.value[selectedIndex.value]
    if (item) { item.action(); emit('close') }
  } else if (e.key === 'Escape') {
    emit('close')
  } else if ((e.metaKey || e.ctrlKey) && e.key === 'l') {
    if (currentKind.value !== null) {
      e.preventDefault()
      toggleScopeLock()
    }
  }
}

onMounted(() => {
  scopeLocked.value = readScopeLock()
  inputRef.value?.focus()
  indexAllNotes()
  indexWritableNotesSpaces()
})
</script>

<template>
  <Teleport to="body">
    <div class="fixed inset-0 z-[9999] flex items-start justify-center pt-[15vh]">
      <!-- Backdrop -->
      <div class="absolute inset-0 bg-black/50" @mousedown="emit('close')" />

      <!-- Panel -->
      <div class="relative w-full max-w-2xl mx-4 bg-white rounded-xl shadow-2xl overflow-hidden">
        <!-- Search input row -->
        <div class="flex items-center px-4 border-b border-gray-100">
          <div class="i-carbon-search text-gray-400 text-lg shrink-0" />
          <input
            ref="inputRef"
            v-model="query"
            type="text"
            :placeholder="t('palette.searchPlaceholder')"
            class="flex-1 px-3 py-3.5 text-sm bg-transparent outline-none border-none"
            @keydown="handleKeydown"
          />
          <!-- Scope-lock pill (only when a current kind is active) -->
          <button
            v-if="currentKind !== null"
            class="shrink-0 ml-2 px-2 py-0.5 rounded text-[0.65rem] font-mono uppercase tracking-wide border transition-colors"
            :class="scopeLocked
              ? 'bg-indigo-50 border-indigo-200 text-indigo-600'
              : 'bg-gray-50 border-gray-200 text-gray-400 hover:text-gray-600'"
            :title="scopeLocked ? 'Unlock scope (Ctrl+L)' : 'Lock to current kind (Ctrl+L)'"
            @mousedown.prevent="toggleScopeLock"
          >
            {{ scopeLockLabel }}
          </button>
          <div
            v-if="notesLoading"
            class="i-carbon-circle-dash text-gray-300 text-base shrink-0 ml-2 animate-spin"
          />
        </div>

        <!-- Results -->
        <div class="max-h-[60vh] overflow-y-auto">
          <template v-if="groupedResults.length">
            <div v-for="group in groupedResults" :key="group.label">
              <div class="text-[0.65rem] uppercase tracking-widest text-gray-400 px-4 pt-3 pb-1">
                {{ group.label }}
              </div>
              <button
                v-for="(item, i) in group.items"
                :id="`palette-item-${group.startIndex + i}`"
                :key="item.id"
                :data-testid="`palette-result-${group.startIndex + i}`"
                class="w-full flex items-center gap-3 px-4 py-2.5 text-left cursor-pointer border-none transition-colors"
                :class="group.startIndex + i === selectedIndex
                  ? 'bg-indigo-50 text-indigo-700'
                  : 'bg-white text-gray-800 hover:bg-gray-100'"
                @mousedown.prevent="item.action(); emit('close')"
                @mousemove="selectedIndex = group.startIndex + i"
              >
                <div
                  class="text-lg shrink-0"
                  :class="[item.icon, group.startIndex + i === selectedIndex ? 'text-indigo-500' : 'text-gray-400 op-70']"
                />
                <span class="text-sm flex-1 truncate">{{ item.label }}</span>
                <span v-if="item.description" class="text-xs text-gray-400 shrink-0 ml-2 truncate max-w-[8rem]">
                  {{ item.description }}
                </span>
                <!-- Kind badge: subtle monospace chip on the right edge -->
                <span
                  v-if="item.kindBadge"
                  class="kind-badge shrink-0 ml-1 px-1.5 py-px rounded text-[0.6rem] font-mono tracking-wide"
                  :class="{
                    'bg-blue-50 text-blue-400':   item.kindBadge === 'NOTE',
                    'bg-amber-50 text-amber-500': item.kindBadge === 'POST',
                    'bg-emerald-50 text-emerald-500': item.kindBadge === 'PAGE',
                  }"
                >{{ item.kindBadge }}</span>
              </button>
            </div>
          </template>
          <div v-else class="text-sm text-gray-400 text-center py-8">
            {{ t('palette.noResults') }}
          </div>
        </div>
      </div>
    </div>
  </Teleport>
</template>
