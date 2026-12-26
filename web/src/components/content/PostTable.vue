<script setup lang="ts">
import { ref, computed, onMounted, nextTick, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import type { PostEntry, UpdatePost, TagInfo } from '@/api/types'
import { useUiDates } from '@/composables/useUiDates'
import { useSelection } from '@/composables/useSelection'
import { licenseName } from '@/data/licenses'
import AnchoredPanel from '@/components/ui/AnchoredPanel.vue'
import { DEFAULT_POST_COLUMNS, type PostColumn } from './post-columns'
import { isDraft, postStatus, statusVariant, storedPublishAt } from '@/utils/post-status'
import { usePublicationClock } from '@/composables/usePublicationClock'
import { useScheduleBlockedLabel } from '@/composables/useScheduleBlockedLabel'
import Badge from '@/components/ui/Badge.vue'
import PostStatusPill from './PostStatusPill.vue'
import QuickEditRow from './QuickEditRow.vue'
import { HttpError } from '@/api/http-error'
import { toErrorMessage } from '@/utils/error'
import { comparePublicationDates } from '@/utils/publication-date'


const { t } = useI18n()
const { date: formatDate, dateTime } = useUiDates()
const scheduleBlockedLabel = useScheduleBlockedLabel()

const props = withDefaults(defineProps<{
  posts: PostEntry[]
  includeTags?: string[]
  excludeTags?: string[]
  allTags: TagInfo[]
  spaceTypeMap?: Record<string, string>
  savePost: (post: PostEntry, data: UpdatePost) => Promise<void>
  columns?: PostColumn[]
  /** Enable tree mode — indented title column with expand/collapse */
  tree?: boolean
  /** Space-scoped view: show only the category in Location, drop the type badge. */
  hideSpace?: boolean
  /** Name of the license a post without its own license gets. */
  defaultLicense: (post: PostEntry) => string
}>(), {
  includeTags: () => [],
  excludeTags: () => [],
  tree: false,
  hideSpace: false,
  columns: () => [...DEFAULT_POST_COLUMNS],
})

const emit = defineEmits<{
  open: [post: PostEntry]
  move: [posts: PostEntry[]]
  delete: [posts: PostEntry[]]
  'toggle-include-tag': [tag: string]
}>()

const publicationNow = usePublicationClock(() => props.posts)
const isVisible = (key: PostColumn) => props.columns.includes(key)
const columnCount = computed(() => 3 + props.columns.filter(key => key !== 'title').length)
const locationLabel = computed(() => t(props.hideSpace ? 'content.postTable.columnCategory' : 'content.postTable.columnLocation'))
const postLocation = (post: PostEntry) => props.hideSpace ? post.category : `${post.space}/${post.category}`
const statusLabels = computed(() => ({ draft: t('content.postTable.statusDraft'), scheduled: t('content.postTable.statusScheduled'), published: t('content.postTable.statusPublished'), invalidPublishAt: t('content.postTable.statusInvalidPublishAt'), scheduleBlocked: scheduleBlockedLabel() }))
/** The stored value behind an invalid publish time badge, as its title. */
function statusTitle(post: PostEntry): string | undefined {
  return postStatus(post, publicationNow.value) === 'invalidPublishAt' ? t('content.postTable.storedValue', { value: storedPublishAt(post) ?? '' }) : undefined
}
function modifiedDate(post: PostEntry) {
  return post.modified && post.modified > 0 ? formatDate(post.modified / 1000) : '—'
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
    arr.slice().sort((a, b) => a.title.localeCompare(b.title) * (sortDir.value === 'asc' ? 1 : -1))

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

const sortBy = ref<'date' | 'title' | 'location' | 'modified'>(props.tree ? 'title' : 'modified')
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
      cmp = comparePublicationDates(a.date, b.date)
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

/** An administrator may not move or trash a blocked post of another author. */
const selectionLimited = computed(() => sortedPosts.value.some(post => post.limited_editing && selected.value.has(postKey(post))))

function emitMoveSelected() {
  const toMove = sortedPosts.value.filter(p => selected.value.has(postKey(p)))
  if (toMove.length > 0) emit('move', toMove)
}

function emitDeleteSelected() {
  const toDelete = sortedPosts.value.filter(p => selected.value.has(postKey(p)))
  if (toDelete.length > 0) emit('delete', toDelete)
}

// A rejected save leaves this row and its local field values mounted.
const editingKey = ref<string | null>(null)
const quickEditSaving = ref(false)
const quickEditError = ref<{ message: string; retry: boolean } | null>(null)
let editTrigger: HTMLButtonElement | null = null
function startQuickEdit(post: PostEntry) {
  if (quickEditSaving.value) return
  editTrigger = document.activeElement instanceof HTMLButtonElement ? document.activeElement : null
  quickEditError.value = null
  editingKey.value = postKey(post)
}
async function closeQuickEdit() {
  if (quickEditSaving.value) return
  editingKey.value = null
  quickEditError.value = null
  await nextTick()
  editTrigger?.focus()
}
/** Whether the server refused the edit itself, so that sending it again gives the same answer. */
function isRefused(error: unknown): boolean {
  return error instanceof HttpError && error.status >= 400 && error.status < 500 && ![408, 429].includes(error.status)
}
async function handleQuickSave(post: PostEntry, data: UpdatePost) {
  if (quickEditSaving.value) return
  quickEditSaving.value = true
  quickEditError.value = null
  try {
    await props.savePost(post, data)
    quickEditSaving.value = false
    await closeQuickEdit()
  } catch (e) {
    const retry = !isRefused(e)
    quickEditError.value = { message: retry ? t('content.quickEditRow.saveFailed') : toErrorMessage(e), retry }
  } finally {
    quickEditSaving.value = false
  }
}
const mobileSort = computed({
  get: () => `${sortBy.value}:${sortDir.value}`,
  set: (value: string) => {
    const [key, direction] = value.split(':')
    if (key === 'title' || key === 'modified' || key === 'date' || key === 'location') sortBy.value = key
    sortDir.value = direction === 'asc' ? 'asc' : 'desc'
  },
})
function sortLabel(key: typeof sortBy.value) {
  return sortBy.value === key ? (sortDir.value === 'asc' ? 'ascending' : 'descending') : 'none'
}
const sortColumns = computed(() => [
  { key: 'title' as const, label: showTree.value ? t('content.postTable.columnPage') : t('content.postTable.columnTitle') },
  ...(isVisible('location') ? [{ key: 'location' as const, label: locationLabel.value }] : []),
  ...(isVisible('modified') ? [{ key: 'modified' as const, label: t('content.postTable.columnModified') }] : []),
  ...(isVisible('date') ? [{ key: 'date' as const, label: t('content.postTable.columnPublished') }] : []),
])
watch(() => props.posts, posts => {
  if (editingKey.value && !posts.some(post => postKey(post) === editingKey.value) && !quickEditSaving.value) editingKey.value = null
})
onMounted(() => { if (props.tree) expandAll() })
</script>

<template>
  <div class="post-table-container">
    <div v-if="selected.size" class="post-selection" role="group" :aria-label="t('content.postTable.selectedActions')">
      <strong aria-live="polite">{{ t('content.postTable.selectedCount', { count: selected.size }) }}</strong>
      <button type="button" :disabled="quickEditSaving || selectionLimited" @click="emitMoveSelected"><span class="i-carbon-move" aria-hidden="true" />{{ t('content.postTable.move') }}</button>
      <button type="button" :disabled="quickEditSaving || selectionLimited" @click="emitDeleteSelected"><span class="i-carbon-trash-can" aria-hidden="true" />{{ t('content.postTable.trash') }}</button>
      <button type="button" class="selection-clear" @click="clearSelection">{{ t('content.postTable.clear') }}</button>
    </div>
    <div class="post-table-surface">
      <div v-if="showTree" class="tree-controls">
        <button type="button" @click="expandAll">{{ t('content.postTable.expandAll') }}</button>
        <button type="button" @click="collapseAll">{{ t('content.postTable.collapseAll') }}</button>
        <span>{{ t('content.postTable.treeSummary', { total: posts.length, root: rootCount, children: childCount }) }}</span>
      </div>
      <div class="post-mobile-tools">
        <label class="check-hit"><input type="checkbox" :checked="allSelected" :indeterminate="selected.size > 0 && !allSelected" @change="toggleSelectAll">{{ t('content.postTable.selectAll') }}</label>
        <select v-model="mobileSort" :aria-label="t('content.postTable.sort')">
          <option value="modified:desc">{{ t('content.postTable.sortModifiedNewest') }}</option>
          <option value="modified:asc">{{ t('content.postTable.sortModifiedOldest') }}</option>
          <option value="title:asc">{{ t('content.postTable.sortTitleAsc') }}</option>
          <option value="title:desc">{{ t('content.postTable.sortTitleDesc') }}</option>
          <option value="date:desc">{{ t('content.postTable.sortPublishedNewest') }}</option>
          <option value="date:asc">{{ t('content.postTable.sortPublishedOldest') }}</option>
          <option value="location:asc">{{ locationLabel }}: A–Z</option>
          <option value="location:desc">{{ locationLabel }}: Z–A</option>
        </select>
      </div>
      <div class="post-table-scroll">
        <table role="table" :aria-label="t('content.postTable.posts')" :class="{ 'has-published': isVisible('date'), 'category-only': hideSpace }">
          <thead><tr>
            <th class="select-cell"><label class="check-hit"><input type="checkbox" :aria-label="t('content.postTable.selectAllPosts')" :checked="allSelected" :indeterminate="selected.size > 0 && !allSelected" @change="toggleSelectAll"></label></th>
            <th v-for="column in sortColumns" :key="column.key" :class="`${column.key}-cell`" scope="col" :aria-sort="sortLabel(column.key)">
              <span class="mobile-heading">{{ column.label }}</span>
              <button type="button" class="sort-button" @click="toggleSort(column.key)">{{ column.label }}<span :class="sortBy === column.key ? sortDir === 'asc' ? 'i-carbon-arrow-up' : 'i-carbon-arrow-down' : 'i-carbon-arrows-vertical'" aria-hidden="true" /></button>
            </th>
            <th v-if="isVisible('status')" class="status-cell" scope="col">{{ t('content.postTable.columnStatus') }}</th>
            <th v-if="isVisible('tags')" class="tags-cell" scope="col">{{ t('content.postTable.columnTags') }}</th>
            <th class="actions-cell" scope="col"><span class="sr-only">{{ t('content.postTable.actions') }}</span></th>
          </tr></thead>
          <tbody>
            <template v-for="post in sortedPosts" :key="postKey(post)">
              <tr class="post-row" :class="{ 'post-row--selected': selected.has(postKey(post)), 'post-row--editing': editingKey === postKey(post) }">
                <td class="select-cell"><label class="check-hit"><input type="checkbox" :aria-label="t('content.postTable.selectPost', { title: post.title })" :checked="selected.has(postKey(post))" @change="toggleSelect(post)"></label></td>
                <td class="title-cell">
                  <div class="post-title-content" :style="showTree ? { paddingInlineStart: `${Math.min(treeRowMap.get(postKey(post))?.depth ?? 0, 6) * 16}px` } : undefined">
                    <button v-if="showTree && treeRowMap.get(postKey(post))?.hasChildren" type="button" class="tree-toggle" :aria-expanded="expanded.has(postKey(post))" :aria-label="t(expanded.has(postKey(post)) ? 'content.postTable.collapsePost' : 'content.postTable.expandPost', { title: post.title })" @click="toggleExpand(post)"><span class="i-carbon-chevron-right" :class="{ 'rotate-90': expanded.has(postKey(post)) }" aria-hidden="true" /></button>
                    <div class="post-copy">
                      <router-link class="post-title" :to="`/write/${post.space}/${post.category}/${post.slug}`" @click.exact.prevent="emit('open', post)">{{ post.title }}</router-link>
                      <div v-if="post.summary" class="post-summary">{{ post.summary }}</div>
                    </div>
                  </div>
                </td>
                <td class="location-cell" :class="{ 'column-hidden': !isVisible('location') }"><div class="post-location"><span class="post-category" :title="postLocation(post)">{{ postLocation(post) }}</span><Badge v-if="!hideSpace && spaceTypeMap?.[post.space] && spaceTypeMap[post.space] !== 'blog'" :variant="spaceTypeMap[post.space]!" size="xs">{{ spaceTypeMap[post.space] }}</Badge></div></td>
                <td class="modified-cell" :class="{ 'column-hidden': !isVisible('modified') }"><span class="mobile-label">{{ t('content.postTable.columnModified') }}</span><time :title="post.modified ? dateTime(post.modified / 1000) : undefined">{{ modifiedDate(post) }}</time></td>
                <td v-if="isVisible('date')" class="date-cell"><time>{{ isDraft(post, publicationNow) ? '—' : formatDate(post.date) }}</time></td>
                <td class="status-cell" :class="{ 'column-hidden': !isVisible('status') }">
                  <div class="post-status">
                    <PostStatusPill v-if="post.status && postStatus(post, publicationNow) === 'published'" :status="post.status" />
                    <Badge v-else :variant="statusVariant(postStatus(post, publicationNow))" :title="statusTitle(post)">{{ statusLabels[postStatus(post, publicationNow)] }}</Badge>
                    <span class="mobile-category">{{ postLocation(post) }}</span>
                    <Badge v-if="!hideSpace && spaceTypeMap?.[post.space] && spaceTypeMap[post.space] !== 'blog'" class="mobile-type" :variant="spaceTypeMap[post.space]!" size="xs">{{ spaceTypeMap[post.space] }}</Badge>
                    <Badge v-if="post.sticky" variant="pinned" size="xs">{{ t('content.postTable.pinned') }}</Badge>
                    <Badge v-if="post.visibility === 'unlisted'" variant="unlisted" size="xs">{{ t('content.postTable.unlisted') }}</Badge>
                    <Badge v-if="post.visibility === 'private'" variant="private" size="xs">{{ t('content.postTable.private') }}</Badge>
                    <span v-if="post.license" class="post-license" :title="post.license"><span class="i-carbon-license" aria-hidden="true" />{{ licenseName(post.license) }}</span>
                  </div>
                </td>
                <td class="tags-cell" :class="{ 'column-hidden': !isVisible('tags') }"><div class="post-tags"><button v-for="tag in post.tags" :key="tag" type="button" class="post-tag" :aria-pressed="includeTags.includes(tag)" :class="includeTags.includes(tag) ? 'post-tag--inc' : excludeTags.includes(tag) ? 'post-tag--exc' : ''" @click="emit('toggle-include-tag', tag)">{{ tag }}</button></div></td>
                <td class="actions-cell">
                  <AnchoredPanel :label="t('content.postTable.postActions', { title: post.title })" icon-only :disabled="quickEditSaving">
                    <template #trigger><span class="i-carbon-overflow-menu-horizontal" aria-hidden="true" /></template>
                    <template #default="{ close }">
                      <button type="button" class="panel-option" @click="close(); startQuickEdit(post)"><span class="i-carbon-edit" aria-hidden="true" />{{ t('content.postTable.quickEditTitle') }}</button>
                      <button type="button" class="panel-option" :disabled="post.limited_editing" @click="close(); emit('move', [post])"><span class="i-carbon-move" aria-hidden="true" />{{ t('content.postTable.moveTitle') }}</button>
                      <button type="button" class="panel-option panel-danger" :disabled="post.limited_editing" @click="close(); emit('delete', [post])"><span class="i-carbon-trash-can" aria-hidden="true" />{{ t('content.postTable.trashTitle') }}</button>
                    </template>
                  </AnchoredPanel>
                </td>
              </tr>
              <QuickEditRow v-if="editingKey === postKey(post)" :post="post" :all-tags="allTags" :saving="quickEditSaving" :error="quickEditError" :colspan="columnCount" :default-license="defaultLicense(post)" @save="data => handleQuickSave(post, data)" @cancel="closeQuickEdit" />
            </template>
          </tbody>
        </table>
      </div>
    </div>
  </div>
</template>

<style scoped>
.post-table-container { min-width: 0; container: post-table / inline-size; }
.post-table-surface { background: var(--admin-surface); border: 1px solid var(--admin-border); border-radius: 8px; }
.post-table-scroll { overflow-x: auto; border-radius: inherit; }
table { width: 100%; min-width: 730px; table-layout: fixed; border-collapse: collapse; font-size: 13px; color: var(--admin-fg); }
table.has-published { min-width: 840px; }
th { text-align: left; height: 43px; padding: 0 10px; color: var(--admin-muted); font-size: 12px; font-weight: 500; background: var(--admin-accent-soft); }
td { padding: 14px 10px; vertical-align: middle; }
.post-row { border-top: 1px solid var(--admin-border); }
.post-row:hover, .post-row--selected, .post-row--editing { background: var(--admin-accent-soft); }
.select-cell { width: 40px; padding: 0; }
.location-cell { width: clamp(140px, 18cqi, 240px); }
.category-only .location-cell { width: clamp(100px, 12cqi, 180px); }
.modified-cell, .date-cell { width: 110px; color: var(--admin-muted); font-size: 12px; white-space: nowrap; }
/* Wide enough for the two-segment status pill on one line when the list has room; narrower lists give the
   space back to Title and the pill wraps inside the column. */
.status-cell { width: clamp(140px, calc(100cqi - 690px), 260px); }
.has-published .status-cell { width: clamp(140px, calc(100cqi - 800px), 260px); }
.tags-cell { width: 114px; }
.actions-cell { width: 48px; padding: 4px; }
.check-hit { display: inline-flex; align-items: center; justify-content: center; min-height: 40px; min-width: 40px; gap: 8px; cursor: pointer; }
input[type=checkbox] { accent-color: var(--admin-accent); width: 14px; height: 14px; cursor: pointer; }
.sort-button { display: inline-flex; align-items: center; gap: 5px; min-height: 40px; padding: 0; border: 0; background: none; color: inherit; font: inherit; cursor: pointer; white-space: nowrap; }
.sort-button span { width: 12px; height: 12px; }
/* The table scrolls sideways, which clips what overflows it, so the focus ring is drawn inside the header. */
.sort-button:focus-visible { outline-offset: -2px; }
.sort-button:hover, th[aria-sort=ascending], th[aria-sort=descending] { color: var(--admin-accent); }
.post-title-content { display: flex; align-items: start; gap: 4px; }
.post-copy { min-width: 0; }
.post-title { color: var(--admin-fg); text-decoration: none; font-weight: 600; line-height: 1.5; overflow-wrap: anywhere; }
.post-title:hover { color: var(--admin-accent); }
.post-summary { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; margin-top: 4px; font-size: 12px; line-height: 1.5; color: var(--admin-muted); }
.post-location { display: flex; align-items: center; gap: 5px; }
.post-category { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-family: var(--font-mono, monospace); font-size: 11px; color: var(--admin-muted); }
.post-status, .post-tags { display: flex; flex-wrap: wrap; gap: 5px; align-items: center; }
.post-license { display: inline-flex; align-items: center; gap: 3px; color: var(--admin-muted); font-size: 10px; }
.post-selection { display: flex; align-items: center; flex-wrap: wrap; gap: 10px; padding: 8px 12px; margin-bottom: 10px; border: 1px solid var(--admin-border); border-radius: 6px; background: var(--admin-accent-soft); font-size: 12px; }
.post-selection button, .tree-controls button { display: inline-flex; align-items: center; gap: 5px; border: 0; background: transparent; color: var(--admin-fg); cursor: pointer; min-height: 32px; }
.post-selection button:disabled { opacity: .5; cursor: default; }
.selection-clear { margin-left: auto; }
.tree-controls { display: flex; flex-wrap: wrap; align-items: center; gap: 12px; padding: 4px 12px; color: var(--admin-muted); font-size: 12px; }
.tree-toggle { display: flex; align-items: center; justify-content: center; flex: 0 0 24px; min-height: 24px; border: 0; border-radius: 4px; background: none; color: var(--admin-muted); cursor: pointer; }
.post-mobile-tools, .mobile-label, .mobile-category, .mobile-type, .mobile-heading, .column-hidden { display: none; }
button:focus-visible, a:focus-visible, input:focus-visible, select:focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
.post-tag { display: inline-flex; align-items: center; max-width: 100%; overflow-wrap: anywhere; padding: 2px 8px 2px 7px; border-radius: 6px; font-size: 11.5px; line-height: 1.4; cursor: pointer; background: var(--admin-accent-soft); color: var(--admin-accent-text); border: 1px solid color-mix(in srgb, var(--admin-accent) 22%, transparent); }
.post-tag::before { content: "#"; opacity: .65; margin-right: 1px; }
.post-tag:hover { border-color: var(--admin-accent); }
.post-tag--inc { background: color-mix(in srgb, var(--admin-success) 16%, var(--admin-surface)); color: var(--admin-success-text); border-color: color-mix(in srgb, var(--admin-success) 40%, transparent); }
.post-tag--exc { background: color-mix(in srgb, var(--admin-danger) 16%, var(--admin-surface)); color: var(--admin-danger-text); border-color: color-mix(in srgb, var(--admin-danger) 40%, transparent); }
@container post-table (max-width: 660px) {
  .post-table-scroll { overflow: visible; }
  table, table.has-published { display: block; min-width: 0; }
  thead { position: absolute; width: 1px; height: 1px; padding: 0; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
  thead .sort-button, thead .check-hit { display: none; }
  .mobile-heading { display: inline; }
  tbody { display: block; }
  .post-mobile-tools { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 4px; padding: 5px 10px; color: var(--admin-muted); font-size: 12px; }
  .post-mobile-tools select { min-height: 44px; max-width: 100%; border: 0; background: var(--admin-surface); color: var(--admin-fg); font: inherit; }
  .post-row { display: grid; grid-template-columns: 44px minmax(0, 1fr) 44px; gap: 7px 3px; padding: 12px 5px; }
  td { display: block; width: auto; padding: 0; min-width: 0; }
  .select-cell { grid-column: 1; grid-row: 1 / span 4; width: auto; }
  .check-hit { min-width: 44px; min-height: 44px; }
  .title-cell { grid-column: 2; grid-row: 1; padding-top: 10px; }
  .status-cell, .has-published .status-cell { display: block; grid-column: 2; grid-row: 2; width: auto; }
  .modified-cell { display: flex; gap: 8px; flex-wrap: wrap; grid-column: 2; grid-row: 3; width: auto; font-size: 11px; }
  .tags-cell { display: block; grid-column: 2; grid-row: 4; width: auto; }
  .actions-cell { grid-column: 3; grid-row: 1; width: auto; padding: 0; }
  .actions-cell :deep(.anchored-trigger) { width: 44px; height: 44px; }
  .mobile-label, .mobile-category, .mobile-type { display: inline; }
  .mobile-category { color: var(--admin-muted); font-family: var(--font-mono, monospace); font-size: 11px; overflow-wrap: anywhere; }
  .location-cell, .date-cell { display: none; }
  .post-summary { display: -webkit-box; -webkit-line-clamp: 2; -webkit-box-orient: vertical; white-space: normal; overflow-wrap: anywhere; }
  .post-tag { min-height: 28px; }
  .post-selection button { min-height: 44px; }
  .tree-toggle { min-height: 44px; margin-top: -10px; }
}
</style>
