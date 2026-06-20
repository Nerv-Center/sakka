<script setup lang="ts">
import { ref, computed, onMounted, onBeforeUnmount } from 'vue'
import { useI18n } from 'vue-i18n'
import type { PostEntry, UpdatePost, TagInfo } from '@/api/types'
import { useLocale } from '@/composables/useLocale'
import { useSelection } from '@/composables/useSelection'
import { licenseName } from '@/data/licenses'
import BulkActionBar from '@/components/ui/BulkActionBar.vue'
import Badge from '@/components/ui/Badge.vue'
import QuickEditRow from './QuickEditRow.vue'
import { STORAGE_KEYS } from '@/utils/storage-keys'

const { t } = useI18n()
const { formatDate } = useLocale()

const props = withDefaults(defineProps<{
  posts: PostEntry[]
  includeTags?: string[]
  excludeTags?: string[]
  allTags: TagInfo[]
  spaceTypeMap?: Record<string, string>
  quickEditSaving: boolean
  /** Enable tree mode — indented title column with expand/collapse */
  tree?: boolean
  /** Space-scoped view: show only the category in Location, drop the type badge. */
  hideSpace?: boolean
}>(), {
  includeTags: () => [],
  excludeTags: () => [],
  tree: false,
  hideSpace: false,
})

const emit = defineEmits<{
  open: [post: PostEntry]
  move: [posts: PostEntry[]]
  delete: [posts: PostEntry[]]
  'toggle-include-tag': [tag: string]
  update: [post: PostEntry, data: UpdatePost]
}>()

// --- Column visibility ---

type ColumnKey = 'title' | 'location' | 'date' | 'modified' | 'status' | 'tags'

const COLUMNS = computed<{ key: ColumnKey; label: string }[]>(() => [
  { key: 'title', label: t('content.postTable.columnTitle') },
  { key: 'location', label: t('content.postTable.columnLocation') },
  { key: 'modified', label: t('content.postTable.columnModified') },
  { key: 'date', label: t('content.postTable.columnPublished') },
  { key: 'status', label: t('content.postTable.columnStatus') },
  { key: 'tags', label: t('content.postTable.columnTags') },
])

const DEFAULT_VISIBLE: ColumnKey[] = ['title', 'location', 'modified', 'date', 'status', 'tags']

function loadColumns(): Set<ColumnKey> {
  try {
    const raw = localStorage.getItem(STORAGE_KEYS.POST_COLUMNS)
    if (raw) return new Set(JSON.parse(raw) as ColumnKey[])
  } catch { /* ignore */ }
  return new Set(DEFAULT_VISIBLE)
}

const visibleColumns = ref(loadColumns())
const columnMenuOpen = ref(false)

function toggleColumn(key: ColumnKey) {
  // Title is always visible
  if (key === 'title') return
  const set = new Set(visibleColumns.value)
  if (set.has(key)) set.delete(key)
  else set.add(key)
  visibleColumns.value = set
  localStorage.setItem(STORAGE_KEYS.POST_COLUMNS, JSON.stringify([...set]))
}

function isVisible(key: ColumnKey) {
  return visibleColumns.value.has(key)
}

// --- Tree building (only used when tree prop is true) ---

interface TreeNode {
  post: PostEntry
  children: TreeNode[]
}

interface FlatRow {
  post: PostEntry
  depth: number
  hasChildren: boolean
  isLastChild: boolean
  /** For each ancestor depth (0..depth-1), true = show vertical pipe */
  guides: boolean[]
}

function postKey(p: PostEntry) {
  return `${p.space}/${p.category}/${p.slug}`
}

function buildTree(posts: PostEntry[]): TreeNode[] {
  const slugSet = new Set(posts.map(p => p.slug))
  const childrenOf = new Map<string | null, PostEntry[]>()

  for (const post of posts) {
    const parentKey = post.parent_slug && slugSet.has(post.parent_slug) ? post.parent_slug : null
    if (!childrenOf.has(parentKey)) childrenOf.set(parentKey, [])
    childrenOf.get(parentKey)!.push(post)
  }

  const alpha = (arr: PostEntry[]) =>
    arr.slice().sort((a, b) => a.title.localeCompare(b.title))

  function makeNodes(parentKey: string | null): TreeNode[] {
    return alpha(childrenOf.get(parentKey) ?? []).map(post => ({
      post,
      children: makeNodes(post.slug),
    }))
  }

  return makeNodes(null)
}

function flattenTree(
  nodes: TreeNode[],
  expandedSet: Set<string>,
  depth: number = 0,
  guides: boolean[] = [],
): FlatRow[] {
  const result: FlatRow[] = []
  for (let i = 0; i < nodes.length; i++) {
    const node = nodes[i]!
    const isLast = i === nodes.length - 1
    const hasChildren = node.children.length > 0
    const key = postKey(node.post)

    result.push({
      post: node.post,
      depth,
      hasChildren,
      isLastChild: isLast,
      guides: [...guides],
    })

    if (hasChildren && expandedSet.has(key)) {
      const childGuides = [...guides, !isLast]
      result.push(...flattenTree(node.children, expandedSet, depth + 1, childGuides))
    }
  }
  return result
}

function allParentKeys(nodes: TreeNode[]): string[] {
  const keys: string[] = []
  for (const node of nodes) {
    if (node.children.length > 0) {
      keys.push(postKey(node.post))
      keys.push(...allParentKeys(node.children))
    }
  }
  return keys
}

// --- Tree state ---

const tree = computed(() => props.tree ? buildTree(props.posts) : [])
const expanded = ref(new Set<string>())

// Initialize expanded state when tree data changes
const treeInitialized = ref(false)
computed(() => {
  if (props.tree && !treeInitialized.value && tree.value.length > 0) {
    expanded.value = new Set(allParentKeys(tree.value))
    treeInitialized.value = true
  }
})

function toggleExpand(post: PostEntry) {
  const key = postKey(post)
  const next = new Set(expanded.value)
  if (next.has(key)) next.delete(key)
  else next.add(key)
  expanded.value = next
}

function expandAll() {
  expanded.value = new Set(allParentKeys(tree.value))
}

function collapseAll() {
  expanded.value = new Set()
}

const treeRows = computed(() => props.tree ? flattenTree(tree.value, expanded.value) : [])
const rootCount = computed(() => tree.value.length)
const childCount = computed(() => props.posts.length - rootCount.value)

// --- Sort ---

const sortBy = ref<'date' | 'title' | 'location' | 'modified'>(props.tree ? 'title' : 'date')
const sortDir = ref<'asc' | 'desc'>(props.tree ? 'asc' : 'desc')

/** Whether to actually render tree indentation (tree prop + sorted by title) */
const showTree = computed(() => props.tree && sortBy.value === 'title')

const sortedPosts = computed(() => {
  // Tree mode + sorted by title: use tree order
  if (showTree.value) return treeRows.value.map(r => r.post)

  const result = [...props.posts]
  result.sort((a, b) => {
    let cmp = 0
    if (sortBy.value === 'date') {
      cmp = a.date.localeCompare(b.date)
    } else if (sortBy.value === 'title') {
      cmp = a.title.localeCompare(b.title)
    } else if (sortBy.value === 'location') {
      cmp = `${a.space}/${a.category}`.localeCompare(`${b.space}/${b.category}`)
    } else if (sortBy.value === 'modified') {
      cmp = (a.modified ?? 0) - (b.modified ?? 0)
    }
    return sortDir.value === 'asc' ? cmp : -cmp
  })
  return result
})

function toggleSort(col: 'date' | 'title' | 'location' | 'modified') {
  if (sortBy.value === col) {
    sortDir.value = sortDir.value === 'asc' ? 'desc' : 'asc'
  } else {
    sortBy.value = col
    sortDir.value = col === 'title' || col === 'location' ? 'asc' : 'desc'
  }
}

// --- Tree row lookup (for getting FlatRow data by post) ---

const treeRowMap = computed(() => {
  const map = new Map<string, FlatRow>()
  for (const row of treeRows.value) {
    map.set(postKey(row.post), row)
  }
  return map
})

// --- Selection ---

const { selected, allSelected, toggleSelectAll, toggleSelect, clearSelection } =
  useSelection(() => sortedPosts.value, postKey)

function emitMoveSelected() {
  const toMove = sortedPosts.value.filter(p => selected.value.has(postKey(p)))
  if (toMove.length > 0) emit('move', toMove)
}

function emitDeleteSelected() {
  const toDelete = sortedPosts.value.filter(p => selected.value.has(postKey(p)))
  if (toDelete.length > 0) emit('delete', toDelete)
}

// --- Quick edit ---

const editingKey = ref<string | null>(null)

function startQuickEdit(post: PostEntry) {
  editingKey.value = postKey(post)
}

function handleQuickSave(post: PostEntry, data: UpdatePost) {
  emit('update', post, data)
  editingKey.value = null
}

// Close column menu on outside click
function closeColumnMenu() { columnMenuOpen.value = false }
onMounted(() => {
  document.addEventListener('click', closeColumnMenu)
  // Initialize tree expanded state
  if (props.tree && tree.value.length > 0) {
    expanded.value = new Set(allParentKeys(tree.value))
  }
})
onBeforeUnmount(() => document.removeEventListener('click', closeColumnMenu))
</script>

<template>
  <BulkActionBar v-if="selected.size > 0" :count="selected.size" @clear="clearSelection">
    <button
      class="px-2.5 py-1 text-xs rounded-md bg-admin-surface/15 hover:bg-admin-surface/25 cursor-pointer transition-colors border-none flex items-center gap-1 text-white"
      @click="emitMoveSelected"
    >
      <div class="i-carbon-move text-xs" />
      {{ t('content.postTable.move') }}
    </button>
    <button
      class="px-2.5 py-1 text-xs rounded-md bg-red-500/80 hover:bg-red-500 cursor-pointer transition-colors border-none flex items-center gap-1 text-white"
      @click="emitDeleteSelected"
    >
      <div class="i-carbon-trash-can text-xs" />
      {{ t('content.postTable.trash') }}
    </button>
  </BulkActionBar>

  <!-- Table -->
  <div class="bg-admin-surface rounded-lg ring-1 ring-admin-border overflow-hidden">

    <!-- Tree controls (tree mode only) -->
    <div v-if="showTree" class="flex items-center gap-3 px-4 py-2 border-b border-admin-border text-xs">
      <button
        class="text-admin-muted hover:text-admin-accent bg-transparent border-none cursor-pointer underline underline-offset-2"
        @click="expandAll"
      >{{ t('content.postTable.expandAll') }}</button>
      <button
        class="text-admin-muted hover:text-admin-accent bg-transparent border-none cursor-pointer underline underline-offset-2"
        @click="collapseAll"
      >{{ t('content.postTable.collapseAll') }}</button>
      <span class="text-admin-muted">{{ t('content.postTable.treeSummary', { total: posts.length, root: rootCount, children: childCount }) }}</span>
    </div>

    <table class="w-full text-sm">
      <thead>
        <tr class="border-b border-admin-border bg-admin-accent-soft">
          <th class="py-2.5 px-3 w-8">
            <input
              type="checkbox"
              :checked="allSelected"
              class="accent-admin-accent cursor-pointer"
              @change="toggleSelectAll"
            >
          </th>
          <th
            class="text-left py-2.5 px-4 font-medium text-admin-muted cursor-pointer select-none hover:text-admin-fg transition-colors whitespace-nowrap"
            :class="showTree ? 'min-w-70' : 'w-[30%]'"
            @click="toggleSort('title')"
          >
            {{ showTree ? t('content.postTable.columnPage') : t('content.postTable.columnTitle') }}
            <div v-if="sortBy === 'title'" :class="sortDir === 'asc' ? 'i-carbon-arrow-up' : 'i-carbon-arrow-down'" class="inline-block text-admin-accent text-[10px] ml-0.5 align-middle" />
            <div v-else class="i-carbon-arrows-vertical inline-block text-admin-muted text-[10px] ml-0.5 align-middle" />
          </th>
          <th
            v-if="isVisible('location')"
            class="text-left py-2.5 px-4 font-medium text-admin-muted cursor-pointer select-none hover:text-admin-fg transition-colors whitespace-nowrap"
            @click="toggleSort('location')"
          >
            {{ t('content.postTable.columnLocation') }}
            <div v-if="sortBy === 'location'" :class="sortDir === 'asc' ? 'i-carbon-arrow-up' : 'i-carbon-arrow-down'" class="inline-block text-admin-accent text-[10px] ml-0.5 align-middle" />
            <div v-else class="i-carbon-arrows-vertical inline-block text-admin-muted text-[10px] ml-0.5 align-middle" />
          </th>
          <th
            v-if="isVisible('modified')"
            class="text-left py-2.5 px-4 font-medium text-admin-muted cursor-pointer select-none hover:text-admin-fg transition-colors whitespace-nowrap"
            @click="toggleSort('modified')"
          >
            {{ t('content.postTable.columnModified') }}
            <div v-if="sortBy === 'modified'" :class="sortDir === 'asc' ? 'i-carbon-arrow-up' : 'i-carbon-arrow-down'" class="inline-block text-admin-accent text-[10px] ml-0.5 align-middle" />
            <div v-else class="i-carbon-arrows-vertical inline-block text-admin-muted text-[10px] ml-0.5 align-middle" />
          </th>
          <th
            v-if="isVisible('date')"
            class="text-left py-2.5 px-4 font-medium text-admin-muted cursor-pointer select-none hover:text-admin-fg transition-colors whitespace-nowrap"
            @click="toggleSort('date')"
          >
            {{ t('content.postTable.columnPublished') }}
            <div v-if="sortBy === 'date'" :class="sortDir === 'asc' ? 'i-carbon-arrow-up' : 'i-carbon-arrow-down'" class="inline-block text-admin-accent text-[10px] ml-0.5 align-middle" />
            <div v-else class="i-carbon-arrows-vertical inline-block text-admin-muted text-[10px] ml-0.5 align-middle" />
          </th>
          <th v-if="isVisible('status')" class="text-left py-2.5 px-4 font-medium text-admin-muted">{{ t('content.postTable.columnStatus') }}</th>
          <th v-if="isVisible('tags')" class="text-left py-2.5 px-4 font-medium text-admin-muted">{{ t('content.postTable.columnTags') }}</th>
          <th class="w-12">
            <!-- Column visibility dropdown -->
            <div class="relative">
              <button
                class="text-admin-muted hover:text-admin-fg bg-transparent border-none cursor-pointer p-1 rounded hover:bg-admin-accent-soft transition-colors"
                :title="t('content.postTable.toggleColumnsTitle')"
                @click.stop="columnMenuOpen = !columnMenuOpen"
              >
                <div class="i-carbon-column text-sm"></div>
              </button>
              <div
                v-if="columnMenuOpen"
                class="absolute right-0 top-full mt-1 bg-admin-surface rounded-lg shadow-lg border border-admin-border py-1 z-50 min-w-36"
                @click.stop
              >
                <label
                  v-for="col in COLUMNS"
                  :key="col.key"
                  class="flex items-center gap-2 px-3 py-1.5 text-xs text-admin-muted hover:bg-admin-accent-soft cursor-pointer select-none"
                  :class="col.key === 'title' ? 'opacity-50 cursor-not-allowed' : ''"
                >
                  <input
                    type="checkbox"
                    :checked="isVisible(col.key)"
                    :disabled="col.key === 'title'"
                    class="accent-admin-accent"
                    @change="toggleColumn(col.key)"
                  >
                  {{ col.label }}
                </label>
              </div>
            </div>
          </th>
        </tr>
      </thead>
      <tbody>
        <template v-for="post in sortedPosts" :key="postKey(post)">
        <tr
          class="border-b border-admin-border hover:bg-admin-accent-soft transition-colors group"
          :class="[
            selected.has(postKey(post)) ? 'bg-admin-accent-soft' : '',
            editingKey === postKey(post) ? 'bg-admin-accent-soft' : '',
          ]"
        >
          <td class="py-2.5 px-3">
            <input
              type="checkbox"
              :checked="selected.has(postKey(post))"
              class="accent-admin-accent cursor-pointer"
              @change="toggleSelect(post)"
            >
          </td>

          <!-- Title / Page column -->
          <td class="py-2.5 px-4">
            <div v-if="showTree" class="flex items-center">
              <!-- Tree guides for ancestor levels -->
              <template v-if="treeRowMap.has(postKey(post))">
                <template v-for="(showPipe, gi) in treeRowMap.get(postKey(post))!.guides" :key="'g' + gi">
                  <div class="w-5 shrink-0 self-stretch relative">
                    <div v-if="showPipe" class="absolute left-2.5 top-0 bottom-0 w-px bg-admin-border" />
                  </div>
                </template>

                <!-- Current level connector -->
                <div v-if="treeRowMap.get(postKey(post))!.depth > 0" class="w-5 shrink-0 self-stretch relative">
                  <div
                    class="absolute left-2.5 top-0 w-px bg-admin-border"
                    :class="treeRowMap.get(postKey(post))!.isLastChild ? 'h-1/2' : 'h-full'"
                  />
                  <div class="absolute left-2.5 top-1/2 w-2.5 h-px bg-admin-border" />
                </div>

                <!-- Expand/collapse toggle or leaf spacer -->
                <button
                  v-if="treeRowMap.get(postKey(post))!.hasChildren"
                  class="w-5 h-5 flex items-center justify-center rounded cursor-pointer border-none bg-transparent text-admin-muted hover:bg-admin-accent-soft hover:text-admin-fg transition-colors shrink-0 mr-1"
                  @click.stop="toggleExpand(post)"
                >
                  <div
                    class="i-carbon-chevron-right text-[10px] transition-transform duration-150"
                    :class="expanded.has(postKey(post)) ? 'rotate-90 text-admin-accent' : ''"
                  />
                </button>
                <div v-else class="w-5 shrink-0 mr-1" />

                <!-- Page icon -->
                <div
                  class="i-carbon-document text-xs shrink-0 mr-2"
                  :class="treeRowMap.get(postKey(post))!.hasChildren ? 'text-admin-accent' : 'text-admin-muted'"
                />
              </template>

              <!-- Title content (tree mode) -->
              <div class="min-w-0">
                <button
                  class="text-left font-medium text-admin-fg hover:text-admin-accent transition-colors bg-transparent border-none cursor-pointer p-0 truncate block max-w-md"
                  @click="emit('open', post)"
                >{{ post.title }}</button>
                <div v-if="post.summary" class="text-xs text-admin-muted mt-0.5 truncate max-w-lg">
                  {{ post.summary }}
                </div>
              </div>
            </div>

            <!-- Title content (flat mode) -->
            <template v-else>
              <button
                class="text-left font-medium text-admin-fg hover:text-admin-accent transition-colors bg-transparent border-none cursor-pointer p-0"
                @click="emit('open', post)"
              >
                {{ post.title }}
              </button>
              <div v-if="post.summary" class="text-xs text-admin-muted mt-0.5 truncate max-w-80">
                {{ post.summary }}
              </div>
            </template>
          </td>

          <td v-if="isVisible('location')" class="py-2.5 px-4">
            <div class="font-mono text-xs text-admin-muted">{{ hideSpace ? post.category : `${post.space}/${post.category}` }}</div>
            <Badge
              v-if="!hideSpace && spaceTypeMap?.[post.space] && spaceTypeMap[post.space] !== 'blog'"
              :variant="spaceTypeMap[post.space]!"
              size="xs"
              class="mt-0.5"
            >{{ spaceTypeMap[post.space] }}</Badge>
          </td>
          <td v-if="isVisible('modified')" class="py-2.5 px-4 text-admin-muted">
            {{ post.modified && post.modified > 0 ? formatDate(new Date(post.modified).toISOString().slice(0, 10)) : '—' }}
          </td>
          <td v-if="isVisible('date')" class="py-2.5 px-4 text-admin-muted">
            {{ post.draft ? '—' : formatDate(post.date) }}
          </td>
          <td v-if="isVisible('status')" class="py-2.5 px-4">
            <div class="flex items-center gap-1 flex-wrap">
              <Badge
                dot
                :variant="post.draft ? 'draft' : post.publish_at && new Date(post.publish_at) > new Date() ? 'scheduled' : 'published'"
              >{{ post.draft ? t('content.postTable.statusDraft') : post.publish_at && new Date(post.publish_at) > new Date() ? t('content.postTable.statusScheduled') : t('content.postTable.statusPublished') }}</Badge>
              <Badge v-if="post.sticky" variant="pinned" size="xs" :title="t('content.postTable.pinnedTitle')">{{ t('content.postTable.pinned') }}</Badge>
              <Badge v-if="post.visibility === 'unlisted'" variant="unlisted" size="xs" :title="t('content.postTable.unlistedTitle')">{{ t('content.postTable.unlisted') }}</Badge>
              <span v-if="post.license" class="inline-flex items-center gap-0.5 text-[10px] text-admin-muted" :title="post.license">
                <div class="i-carbon-license text-[10px]"></div>
                {{ licenseName(post.license) }}
              </span>
            </div>
          </td>
          <td v-if="isVisible('tags')" class="py-2.5 px-4">
            <div class="flex flex-wrap gap-1">
              <button
                v-for="tag in post.tags"
                :key="tag"
                class="post-tag"
                :class="includeTags.includes(tag) ? 'post-tag--inc' : excludeTags.includes(tag) ? 'post-tag--exc' : ''"
                @click="emit('toggle-include-tag', tag)"
              >{{ tag }}</button>
            </div>
          </td>
          <td class="py-2.5 px-4 text-right">
            <div class="flex items-center justify-end gap-0.5 opacity-0 group-hover:opacity-100 transition-opacity">
              <button
                class="text-admin-muted hover:text-admin-fg bg-transparent border-none cursor-pointer p-1 rounded hover:bg-admin-accent-soft transition-colors"
                :class="editingKey === postKey(post) ? 'text-admin-accent bg-admin-accent-soft opacity-100!' : ''"
                @click="editingKey === postKey(post) ? editingKey = null : startQuickEdit(post)"
                :title="t('content.postTable.quickEditTitle')"
              >
                <div class="i-carbon-edit text-sm"></div>
              </button>
              <button
                class="text-admin-muted hover:text-admin-accent bg-transparent border-none cursor-pointer p-1 rounded hover:bg-admin-accent-soft transition-colors"
                @click.stop="emit('move', [post])"
                :title="t('content.postTable.moveTitle')"
              >
                <div class="i-carbon-move text-sm"></div>
              </button>
              <button
                class="text-admin-muted hover:text-red-500 bg-transparent border-none cursor-pointer p-1 rounded hover:bg-red-50 transition-colors"
                @click.stop="emit('delete', [post])"
                :title="t('content.postTable.trashTitle')"
              >
                <div class="i-carbon-trash-can text-sm"></div>
              </button>
            </div>
          </td>
        </tr>
        <QuickEditRow
          v-if="editingKey === postKey(post)"
          :post="post"
          :all-tags="allTags"
          :saving="quickEditSaving"
          @save="data => handleQuickSave(post, data)"
          @cancel="editingKey = null"
        />
        </template>
      </tbody>
    </table>
  </div>
</template>

<style scoped>
/* Distinctive tag chips — accent #pills (was muted plain text). Include /
   exclude states reuse the status tokens; color-mix keeps them readable in
   both light and dark. */
.post-tag {
  display: inline-flex; align-items: center;
  padding: 2px 8px 2px 7px; border-radius: 6px;
  font-size: 11.5px; line-height: 1.4; cursor: pointer; transition: 0.12s;
  background: var(--admin-accent-soft); color: var(--admin-accent);
  border: 1px solid color-mix(in srgb, var(--admin-accent) 22%, transparent);
}
.post-tag::before { content: "#"; opacity: 0.55; margin-right: 1px; }
.post-tag:hover { border-color: var(--admin-accent); }
.post-tag--inc {
  background: color-mix(in srgb, var(--admin-success) 16%, transparent);
  color: var(--admin-success);
  border-color: color-mix(in srgb, var(--admin-success) 40%, transparent);
}
.post-tag--exc {
  background: color-mix(in srgb, var(--admin-danger) 16%, transparent);
  color: var(--admin-danger);
  border-color: color-mix(in srgb, var(--admin-danger) 40%, transparent);
}
</style>
