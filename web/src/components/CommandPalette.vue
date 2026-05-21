<script setup lang="ts">
import { ref, computed, watch, nextTick, onMounted } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { listPostsLight } from '@/api/client'
import { rankPosts, rankPostsByTag } from '@/utils/rank-posts'
import { noteRoute } from '@/utils/note-paths'
import { todayDateSlug } from '@/utils/daily-note'
import type { PostEntry, PostLight, SpaceInfo } from '@/api/types'

const props = defineProps<{
  posts: PostEntry[]
  spaces: SpaceInfo[]
}>()

const emit = defineEmits<{ close: [] }>()

const router = useRouter()
const { t } = useI18n()
const query = ref('')
const selectedIndex = ref(0)
const inputRef = ref<HTMLInputElement | null>(null)

// ── Notes index ─────────────────────────────────────────────────────────────

interface PaletteNote extends PostLight {
  spaceSlug: string
  spaceName: string
}

const allNotes = ref<PaletteNote[]>([])
const notesLoading = ref(false)

const notesSpaces = computed(() =>
  props.spaces.filter(s => s.space_type === 'notes'),
)

async function indexAllNotes() {
  if (notesLoading.value) return
  notesLoading.value = true
  try {
    const results = await Promise.allSettled(
      notesSpaces.value.map(s =>
        listPostsLight(s.slug, { limit: 100 }).then(notes =>
          notes.map((n): PaletteNote => ({ ...n, spaceSlug: s.slug, spaceName: s.name })),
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

// ── Palette item types ───────────────────────────────────────────────────────

interface PaletteItem {
  id: string
  label: string
  description?: string
  icon: string
  action: () => void
}

interface GroupedResult {
  label: string
  startIndex: number
  items: PaletteItem[]
}

// ── Command items ────────────────────────────────────────────────────────────

const navItems = computed((): PaletteItem[] => [
  { id: 'nav-dashboard', label: t('palette.nav.dashboard'), icon: 'i-carbon-dashboard',   action: () => router.push('/dashboard') },
  { id: 'nav-posts',     label: t('palette.nav.posts'),     icon: 'i-carbon-document',    action: () => router.push('/posts') },
  { id: 'nav-media',     label: t('palette.nav.media'),     icon: 'i-carbon-image',       action: () => router.push('/media') },
  { id: 'nav-library',   label: t('palette.nav.library'),   icon: 'i-carbon-catalog',     action: () => router.push('/library') },
  { id: 'nav-spaces',    label: t('palette.nav.spaces'),    icon: 'i-carbon-categories',  action: () => router.push('/spaces') },
  { id: 'nav-trash',     label: t('palette.nav.trash'),     icon: 'i-carbon-trash-can',   action: () => router.push('/trash') },
  { id: 'nav-themes',    label: t('palette.nav.themes'),    icon: 'i-carbon-paint-brush', action: () => router.push('/themes') },
  { id: 'nav-settings',  label: t('palette.nav.settings'),  icon: 'i-carbon-settings',    action: () => router.push('/settings') },
  { id: 'nav-view-site', label: t('palette.nav.viewSite'),  icon: 'i-carbon-launch',      action: () => window.open('/', '_blank') },
])

const newNoteItems = computed((): PaletteItem[] =>
  notesSpaces.value.map(s => ({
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

function noteToItem(n: PaletteNote): PaletteItem {
  const categoryLabel = n.category_slug ? n.category_slug : ''
  return {
    id: `note-${n.spaceSlug}-${n.category_slug}-${n.slug}`,
    label: n.title || n.slug,
    description: categoryLabel ? `${n.spaceName} / ${categoryLabel}` : n.spaceName,
    icon: 'i-carbon-document',
    action: () => {
      router.push(noteRoute(n.spaceSlug, n.category_slug, n.slug))
      emit('close')
    },
  }
}

// ── Grouped results computation ──────────────────────────────────────────────

const groupedResults = computed((): GroupedResult[] => {
  const q = query.value.trim()
  const qLower = q.toLowerCase()
  const results: GroupedResult[] = []
  let idx = 0

  if (!q) {
    // ── Empty query: show recent notes + full nav ────────────────────────────

    // Notes section: top MAX_NOTES_RESULTS by recency
    if (notesSpaces.value.length > 0) {
      const recentNotes = allNotes.value.slice(0, MAX_NOTES_RESULTS).map(noteToItem)
      if (recentNotes.length > 0) {
        results.push({ label: t('palette.groups.notes'), startIndex: idx, items: recentNotes })
        idx += recentNotes.length
      }
    }

    // Navigation commands
    const allNavItems = [...navItems.value, ...todaysNoteItems.value, ...newNoteItems.value]
    if (allNavItems.length) {
      results.push({ label: t('palette.groups.commands'), startIndex: idx, items: allNavItems })
      idx += allNavItems.length
    }

    return results
  }

  // ── With query: ranked notes + filtered commands ─────────────────────────

  // Prefix dispatch (single mode for now — `#tag`). When more prefixes land
  // (`>command`, `:graph`, `[[note`, etc.) extract a mode-router rather than
  // nesting more branches here.
  const isTagMode = q.startsWith('#')
  const tagQuery = isTagMode ? q.slice(1) : q

  // Notes: rank by tag when in tag mode, else by slug/title relevance.
  const rankedNotes = (isTagMode
    ? rankPostsByTag(allNotes.value, tagQuery)
    : rankPosts(allNotes.value, q)) as PaletteNote[]
  const matchedNotes = rankedNotes.slice(0, MAX_NOTES_RESULTS)

  if (matchedNotes.length > 0) {
    results.push({
      label: t('palette.groups.notesCount', { n: matchedNotes.length }),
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

  // Also add "Create note '<query>' in <space>" entries for each notes space
  // (capped at MAX_CREATE_SPACES) — shown when no exact slug match
  const hasExactSlugMatch = allNotes.value.some(n => n.slug === q.toLowerCase())
  if (!hasExactSlugMatch && notesSpaces.value.length > 0) {
    const createSpaces = notesSpaces.value.slice(0, MAX_CREATE_SPACES)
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
      if (p.space && spaceTypeMap.get(p.space) === 'notes') continue // handled by notes section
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
  }
}

onMounted(() => {
  inputRef.value?.focus()
  indexAllNotes()
})
</script>

<template>
  <Teleport to="body">
    <div class="fixed inset-0 z-[9999] flex items-start justify-center pt-[15vh]">
      <!-- Backdrop -->
      <div class="absolute inset-0 bg-black/50" @mousedown="emit('close')" />

      <!-- Panel -->
      <div class="relative w-full max-w-2xl mx-4 bg-white rounded-xl shadow-2xl overflow-hidden">
        <!-- Search input -->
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
          <div
            v-if="notesLoading"
            class="i-carbon-circle-dash text-gray-300 text-base shrink-0 animate-spin"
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
