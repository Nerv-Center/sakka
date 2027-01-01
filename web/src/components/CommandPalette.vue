<script setup lang="ts">
import { ref, computed, watch, nextTick, onMounted } from 'vue'
import { useRouter, useRoute } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { useAuth } from '@/composables/useAuth'
import { listPostsLight } from '@/api/client'
import { getWritableSpaceSlugs } from '@/composables/useSpaceRole'
import { rankPosts, rankPostsByTag } from '@/utils/rank-posts'
import { newNoteRoute, noteRoute } from '@/utils/note-paths'
import { todayDateSlug } from '@/utils/daily-note'
import { STORAGE_KEYS } from '@/utils/storage-keys'
import { useModalDialog } from '@/composables/useModalDialog'
import type { PostEntry, PostLight, SpaceInfo } from '@/api/types'
import Badge from '@/components/ui/Badge.vue'
import EmptyState from '@/components/ui/EmptyState.vue'

const props = defineProps<{
  posts: PostEntry[]
  postsLoading?: boolean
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
const dialogRef = ref<HTMLDialogElement | null>(null)

// Open while mounted; Escape and a backdrop click close it.
useModalDialog(dialogRef, () => emit('close'), () => ({ closeOnBackdrop: true, initialFocus: inputRef.value ?? undefined }))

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

/** Fetch per-space write roles for all notes spaces (cached via shared
 *  module-level Map with 30 s TTL — see getWritableSpaceSlugs). */
async function indexWritableNotesSpaces() {
  writableNotesSpaceSlugs.value = await getWritableSpaceSlugs(
    notesSpaces.value.map(s => s.slug),
  )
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
  kind?: SpaceKind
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
// The gating mirrors the `atoms.ts` `requiredRole` logic, collapsed to the
// 2-tier system: admin | user.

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

// "Today's note in X" is a writing affordance — opening today's daily note
// to write into it. Read-only users would land in the editor on a doc they
// cannot save. Mirror the write-gating used by `newNoteItems` above.
const todaysNoteItems = computed((): PaletteItem[] =>
  notesSpaces.value
    .filter(s => writableNotesSpaceSlugs.value.has(s.slug))
    .map(s => ({
      id: `todays-note-${s.slug}`,
      label: t('palette.todaysNoteIn', { name: s.name }),
      description: s.slug,
      icon: 'i-carbon-calendar',
      action: () => {
        router.push(newNoteRoute(s.slug, 'daily', todayDateSlug()))
        emit('close')
      },
    })),
)

// ── "Create new" suggestion items (shown when query has no exact match) ───────

const MAX_CREATE_SPACES = 2
const MAX_NOTES_RESULTS = 8
const MAX_NAV_RESULTS = 9   // full nav list is short

/** Badge colour per kind, matching the space type badges in the posts table. */
const KIND_BADGE_VARIANT: Record<SpaceKind, string> = { notes: 'notes', blog: 'gray', wiki: 'wiki' }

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
    kind: n.spaceType,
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

/** A short query matches most posts of a large site, and the palette draws every result. */
const MAX_POSTS_PER_TYPE = 100

/** The posts to show of those that match `text`. When some have to go, those with the text in the title stay first. */
function firstMatches(posts: PostEntry[], text: string): PostEntry[] {
  if (posts.length <= MAX_POSTS_PER_TYPE) return posts
  const [exact, inTitle, elsewhere] = [[], [], []] as [PostEntry[], PostEntry[], PostEntry[]]
  for (const post of posts) {
    const title = post.title.toLowerCase()
    const matches = title === text ? exact : title.includes(text) ? inTitle : elsewhere
    matches.push(post)
  }
  return [...exact, ...inTitle, ...elsewhere].slice(0, MAX_POSTS_PER_TYPE)
}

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

  // Every post from the `posts` prop, and the notes that the content section does not show
  if (props.posts.length > 0) {
    const spaceTypeMap = new Map(props.spaces.map(s => [s.slug, s.space_type]))
    const typeConfig: Record<string, { label: string; icon: string }> = {
      wiki:  { label: t('palette.groups.wiki'),  icon: 'i-carbon-book' },
      notes: { label: t('palette.groups.notes'), icon: 'i-carbon-notebook' },
      blog:  { label: t('palette.groups.posts'), icon: 'i-carbon-document' },
    }
    const inContent = new Set(matchedNotes.map(n => `${n.spaceSlug}/${n.category_slug}/${n.slug}`))
    const byType = new Map<string, PostEntry[]>()
    for (const p of props.posts) {
      const isHidden = inContent.has(`${p.space}/${p.category}/${p.slug}`) || (scopeLocked.value && currentKind.value !== null && currentKind.value !== 'notes')
      if (spaceTypeMap.get(p.space) === 'notes' && isHidden) continue
      const matchText = [p.title, p.slug, p.space, p.category, ...p.tags]
        .join(' ').toLowerCase()
      if (!matchText.includes(qLower)) continue
      const spaceType = spaceTypeMap.get(p.space) || 'blog'
      const group = byType.get(spaceType) || []
      group.push(p)
      byType.set(spaceType, group)
    }
    for (const type of ['blog', 'wiki', 'notes']) {
      const matches = byType.get(type)
      if (matches) {
        const cfg = typeConfig[type] ?? typeConfig.blog!
        const items = firstMatches(matches, qLower).map((p): PaletteItem => ({
          id: `post-${p.space}-${p.category}-${p.slug}`,
          label: p.title || p.slug,
          description: `${p.space} / ${p.category}`,
          icon: cfg.icon,
          action: () => router.push(type === 'notes' ? noteRoute(p.space, p.category, p.slug) : `/editor/${p.space}/${p.category}/${p.slug}`),
        }))
        results.push({ label: cfg.label, startIndex: idx, items })
        idx += items.length
      }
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
      action: () => router.push(`/s/${s.slug}`),
    }))
  if (spaceItems.length) {
    results.push({ label: t('palette.groups.spaces'), startIndex: idx, items: spaceItems })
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
  } else if ((e.metaKey || e.ctrlKey) && e.key === 'l') {
    if (currentKind.value !== null) {
      e.preventDefault()
      toggleScopeLock()
    }
  }
}

onMounted(() => {
  scopeLocked.value = readScopeLock()
  indexAllNotes()
  indexWritableNotesSpaces()
})
</script>

<template>
  <dialog
    ref="dialogRef"
    :aria-label="t('palette.label')"
    class="mt-[15vh] mx-auto mb-auto w-[calc(100%-2rem)] max-w-2xl max-h-none bg-admin-surface rounded-xl shadow-2xl overflow-hidden backdrop:bg-black/50"
  >
    <!-- 15vh from the top, centred across: base.css's margin reset removes
         the browser's margin:auto, so each side is set. -->
    <!-- Search input row -->
    <div class="flex items-center px-4 border-b border-admin-border">
      <div class="i-carbon-search text-admin-muted text-lg shrink-0" />
      <input
        ref="inputRef"
        v-model="query"
        data-search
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
          ? 'bg-admin-accent-soft border-admin-accent text-admin-accent-text'
          : 'bg-admin-surface border-admin-border text-admin-muted hover:text-admin-muted'"
        :title="scopeLocked ? 'Search all types (Ctrl+L)' : 'Search only this type (Ctrl+L)'"
        @mousedown.prevent="toggleScopeLock"
      >
        {{ scopeLockLabel }}
      </button>
      <div
        v-if="notesLoading || postsLoading"
        class="i-carbon-circle-dash text-admin-muted text-base shrink-0 ml-2 animate-spin"
      />
    </div>

    <!-- Results -->
    <div class="max-h-[60vh] overflow-y-auto">
      <template v-if="groupedResults.length">
        <div v-for="group in groupedResults" :key="group.label">
          <div class="text-[0.65rem] uppercase tracking-widest text-admin-muted px-4 pt-3 pb-1">
            {{ group.label }}
          </div>
          <button
            v-for="(item, i) in group.items"
            :id="`palette-item-${group.startIndex + i}`"
            :key="item.id"
            :data-testid="`palette-result-${group.startIndex + i}`"
            class="w-full flex items-center gap-3 px-4 py-2.5 text-left cursor-pointer border-none transition-colors"
            :class="group.startIndex + i === selectedIndex
              ? 'bg-admin-accent-soft text-admin-accent-text'
              : 'bg-admin-surface text-admin-fg hover:bg-admin-surface'"
            @mousedown.prevent="item.action(); emit('close')"
            @mousemove="selectedIndex = group.startIndex + i"
          >
            <div
              class="text-lg shrink-0"
              :class="[item.icon, group.startIndex + i === selectedIndex ? 'text-admin-accent' : 'text-admin-muted op-70']"
            />
            <span class="text-sm flex-1 truncate">{{ item.label }}</span>
            <span v-if="item.description" class="text-xs text-admin-muted shrink-0 ml-2 truncate max-w-[8rem]">
              {{ item.description }}
            </span>
            <Badge
              v-if="item.kindBadge"
              :variant="KIND_BADGE_VARIANT[item.kind ?? 'blog']"
              size="xs"
              class="kind-badge shrink-0 ml-1"
            >{{ item.kindBadge }}</Badge>
          </button>
        </div>
      </template>
      <EmptyState v-else-if="!notesLoading && !postsLoading" compact>{{ t('palette.noResults') }}</EmptyState>
    </div>
  </dialog>
</template>
