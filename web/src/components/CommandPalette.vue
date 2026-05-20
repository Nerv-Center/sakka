<script setup lang="ts">
import { ref, computed, watch, nextTick, onMounted } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import type { PostEntry, SpaceInfo } from '@/api/types'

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

const noteSpaces = computed(() =>
  props.spaces.filter(s => s.space_type === 'notes')
)

const newNoteItems = computed((): PaletteItem[] =>
  noteSpaces.value.map(s => ({
    id: `new-note-${s.slug}`,
    label: t('palette.newNoteIn', { name: s.name }),
    description: s.slug,
    icon: 'i-carbon-notebook',
    action: () => router.push(`/write/${s.slug}`),
  }))
)

const groupedResults = computed((): GroupedResult[] => {
  const q = query.value.toLowerCase().trim()
  const results: GroupedResult[] = []
  let idx = 0

  const navFiltered = navItems.value.filter(item => !q || item.label.toLowerCase().includes(q))
  if (navFiltered.length) {
    results.push({ label: t('palette.groups.navigation'), startIndex: idx, items: navFiltered })
    idx += navFiltered.length
  }

  // "New note in <space>" commands — shown always (filtered by query if present)
  const noteFiltered = newNoteItems.value.filter(
    item => !q || item.label.toLowerCase().includes(q) || (item.description ?? '').toLowerCase().includes(q)
  )
  if (noteFiltered.length) {
    results.push({ label: t('palette.groups.notes'), startIndex: idx, items: noteFiltered })
    idx += noteFiltered.length
  }

  if (q) {
    // Build space type lookup
    const spaceTypeMap = new Map(props.spaces.map(s => [s.slug, s.space_type]))

    const typeConfig: Record<string, { label: string; icon: string }> = {
      wiki:  { label: t('palette.groups.wiki'),  icon: 'i-carbon-book' },
      notes: { label: t('palette.groups.notes'), icon: 'i-carbon-notebook' },
      blog:  { label: t('palette.groups.posts'), icon: 'i-carbon-document' },
    }

    // Group content by space type
    const byType = new Map<string, PaletteItem[]>()
    for (const p of props.posts) {
      const matchText = [p.title, p.slug, p.space, p.category, ...p.tags]
        .join(' ').toLowerCase()
      if (!matchText.includes(q)) continue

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

    // Emit groups in display order: posts, wiki, notes
    for (const type of ['blog', 'wiki', 'notes']) {
      const items = byType.get(type)
      if (items?.length) {
        const cfg = typeConfig[type] || typeConfig.blog
        results.push({ label: cfg.label, startIndex: idx, items })
        idx += items.length
      }
    }

    const spaceItems = props.spaces
      .filter(s =>
        s.name.toLowerCase().includes(q) ||
        s.slug.toLowerCase().includes(q),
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

onMounted(() => inputRef.value?.focus())
</script>

<template>
  <Teleport to="body">
    <div class="fixed inset-0 z-[9999] flex items-start justify-center pt-[15vh]">
      <!-- Backdrop -->
      <div class="absolute inset-0 bg-black/50" @mousedown="emit('close')" />

      <!-- Panel -->
      <div class="relative w-full max-w-lg mx-4 bg-white rounded-xl shadow-2xl overflow-hidden">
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
        </div>

        <!-- Results -->
        <div class="max-h-80 overflow-y-auto">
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
                <span v-if="item.description" class="text-xs text-gray-400 shrink-0 ml-2">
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
