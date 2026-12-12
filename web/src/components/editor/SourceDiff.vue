<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { usePostPageI18n } from '../../composables/usePostPageI18n'
import { diffLines, foldUnchanged, sideBySide, type DiffLine, type DiffRow } from '../../utils/line-diff'

const props = defineProps<{ before: string; after: string; layout: 'unified' | 'columns'; beforeLabel?: string; afterLabel?: string }>()
const { t } = usePostPageI18n()

/** A comparison that takes longer than this returns a coarser result, so a large rewrite shows quickly. */
const COMPARISON_TIME_LIMIT_MS = 250
const lines = computed(() => diffLines(props.before, props.after, { timeoutMs: COMPARISON_TIME_LIMIT_MS }).lines)
const expanded = ref(new Set<number>())
/** Rows are drawn 400 at a time, the next 400 when the end of the drawn rows scrolls into view. */
const BATCH = 400
const drawn = ref(BATCH)
watch(lines, () => { expanded.value = new Set(); drawn.value = BATCH })

// Expanded folds are replaced by their lines; the fold index keeps the open state stable.
const rows = computed(() => foldUnchanged(lines.value).flatMap((row, index): ({ row: DiffRow; fold?: number })[] =>
  row.kind === 'fold' && expanded.value.has(index) ? row.lines.map(line => ({ row: line })) : [{ row, fold: index }]))
const pairs = computed(() => sideBySide(lines.value))
const total = computed(() => props.layout === 'unified' ? rows.value.length : pairs.value.length)
// Without IntersectionObserver nothing would draw the rest, so every row is drawn.
const limit = computed(() => typeof IntersectionObserver === 'undefined' ? Infinity : drawn.value)
const shownRows = computed(() => rows.value.slice(0, limit.value))
const shownPairs = computed(() => pairs.value.slice(0, limit.value))
// The sentinel is a new element after each batch, so a new observer reports whether it is already in view.
let observer: IntersectionObserver | undefined, observed: Element | undefined
function watchEnd(element: unknown) {
  if (element === observed) return
  observer?.disconnect(); observer = undefined; observed = undefined
  if (!(element instanceof Element)) return
  observed = element
  observer = new IntersectionObserver(entries => { if (entries.some(entry => entry.isIntersecting)) drawn.value += BATCH })
  observer.observe(element)
}
onBeforeUnmount(() => observer?.disconnect())

function expand(index: number) { expanded.value = new Set(expanded.value).add(index) }
const marker = (line: DiffLine) => line.kind === 'removed' ? '-' : line.kind === 'added' ? '+' : ''
</script>

<template>
  <div class="source-diff">
    <div v-if="layout === 'unified'" class="diff-unified">
      <template v-for="(item, index) in shownRows" :key="index">
        <button v-if="item.row.kind === 'fold'" type="button" class="diff-fold" @click="expand(item.fold!)">
          <span class="i-carbon-chevron-right diff-fold-icon" aria-hidden="true"></span>{{ t('diff.unchangedLines', { n: item.row.count }) }}
        </button>
        <div v-else class="diff-line" :class="item.row.kind">
          <span class="diff-number" aria-hidden="true">{{ item.row.oldLine ?? '' }}</span>
          <span class="diff-number" aria-hidden="true">{{ item.row.newLine ?? '' }}</span>
          <span class="diff-marker" aria-hidden="true">{{ marker(item.row) }}</span>
          <span class="diff-text"><del v-if="item.row.kind === 'removed'">{{ item.row.text }}</del><ins v-else-if="item.row.kind === 'added'">{{ item.row.text }}</ins><template v-else>{{ item.row.text }}</template></span>
        </div>
      </template>
    </div>
    <div v-else class="diff-columns">
      <div v-for="side in (['left', 'right'] as const)" :key="side" class="diff-column">
        <h4 v-if="side === 'left' ? beforeLabel : afterLabel">{{ side === 'left' ? beforeLabel : afterLabel }}</h4>
        <div class="diff-body">
          <div v-for="(pair, index) in shownPairs" :key="index" class="diff-cell" :class="pair[side]?.kind ?? 'empty'"><del v-if="pair[side]?.kind === 'removed'">{{ pair[side]?.text }}</del><ins v-else-if="pair[side]?.kind === 'added'">{{ pair[side]?.text }}</ins><template v-else>{{ pair[side]?.text }}</template></div>
        </div>
      </div>
    </div>
    <div v-if="limit < total" :key="limit" :ref="watchEnd" class="diff-end" aria-hidden="true"></div>
  </div>
</template>

<style scoped>
.diff-unified, .diff-body { border: 1px solid var(--admin-border); border-radius: 4px; background: var(--admin-bg); overflow: hidden; }
.diff-unified { font: 12px/1.6 ui-monospace, SFMono-Regular, Menlo, Consolas, monospace; color: var(--admin-fg); }
.diff-line { display: grid; grid-template-columns: 38px 38px 18px minmax(0, 1fr); }
.diff-number { padding: 0 6px; text-align: right; color: var(--admin-muted); user-select: none; border-right: 1px solid var(--admin-border); }
.diff-marker { text-align: center; user-select: none; color: var(--admin-muted); }
.diff-text { padding: 0 10px 0 2px; white-space: pre-wrap; overflow-wrap: anywhere; }
.diff-line.removed { background: color-mix(in srgb, var(--admin-danger) 14%, transparent); }
.diff-line.added { background: color-mix(in srgb, var(--admin-success) 16%, transparent); }
.diff-line.removed .diff-marker { color: var(--admin-danger-text); font-weight: 700; }
.diff-line.added .diff-marker { color: var(--admin-success-text); font-weight: 700; }
.diff-line.removed .diff-number, .diff-line.added .diff-number { color: var(--admin-fg); }
.diff-fold { display: flex; align-items: center; gap: 8px; width: 100%; padding: 3px 10px 3px 86px; border: 0; border-block: 1px solid var(--admin-border); background: var(--admin-accent-soft); color: var(--admin-accent-text); font-family: inherit; font-size: 12px; line-height: 1.6; text-align: left; cursor: pointer; }
.diff-fold:first-child { border-top: 0; }
.diff-fold:last-child { border-bottom: 0; }
.diff-fold-icon { width: 12px; height: 12px; }
.diff-end { height: 1px; }

.diff-columns { display: grid; grid-template-columns: 1fr 1fr; gap: 16px; }
.diff-column { min-width: 0; }
.diff-column h4 { margin: 0 0 8px; font-size: 12px; font-weight: 600; line-height: 1.4; }
.diff-body { padding: 8px 0; font-size: 13px; line-height: 1.6; color: var(--admin-fg); }
.diff-cell { min-height: 1.6em; padding: 3px 12px; border-left: 3px solid transparent; white-space: pre-wrap; overflow-wrap: anywhere; }
.diff-cell.removed { background: color-mix(in srgb, var(--admin-danger) 12%, transparent); border-left-color: var(--admin-danger); }
.diff-cell.added { background: color-mix(in srgb, var(--admin-success) 14%, transparent); border-left-color: var(--admin-success); }
del, ins { text-decoration: none; }

@media (max-width: 699px) {
  .diff-columns { grid-template-columns: 1fr; }
  .diff-fold { min-height: 44px; }
}
</style>
