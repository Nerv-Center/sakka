<script setup lang="ts">
import { ref, onMounted } from 'vue'
import { useI18n } from 'vue-i18n'
import { listLibModules } from '@/api/client'
import type { LibModule } from '@/api/types'
import { useEditorState } from '@/composables/useEditorState'

const { t } = useI18n()

defineProps<{ zone: 'header' | 'panel' }>()

const { body, editorView } = useEditorState()

const modules = ref<LibModule[]>([])
const expanded = ref<Set<string>>(new Set())
const loading = ref(true)

onMounted(async () => {
  try {
    modules.value = await listLibModules()
  } catch {
    // Silently fail — library is optional
  } finally {
    loading.value = false
  }
})

function toggle(name: string) {
  if (expanded.value.has(name)) {
    expanded.value.delete(name)
  } else {
    expanded.value.add(name)
  }
}

function escapeRegex(s: string): string {
  return s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
}

function insertExport(mod: LibModule, exportName: string) {
  const view = editorView.value
  if (!view) return

  const doc = body.value

  // Check if this module is already imported
  const importPattern = new RegExp(
    `^#import\\s+"${escapeRegex(mod.filename)}"\\s*:\\s*(.+)$`,
    'm',
  )
  const match = doc.match(importPattern)

  const changes: Array<{ from: number; to?: number; insert: string }> = []

  if (match) {
    // Module already imported — check if export is already in the list
    const existing = match[1]!.split(',').map(s => s.trim())
    if (!existing.includes(exportName)) {
      // Merge into existing import line
      const lineStart = match.index!
      const lineEnd = lineStart + match[0].length
      const newLine = `#import "${mod.filename}": ${[...existing, exportName].join(', ')}`
      changes.push({ from: lineStart, to: lineEnd, insert: newLine })
    }
  } else {
    // New import — insert after existing imports or at top
    const lines = doc.split('\n')
    let insertLine = 0
    for (let i = 0; i < lines.length; i++) {
      if (lines[i]!.startsWith('#import ')) {
        insertLine = i + 1
      } else if (insertLine > 0) {
        break
      }
    }
    const insertPos = lines.slice(0, insertLine).join('\n').length + (insertLine > 0 ? 1 : 0)
    const prefix = insertLine === 0 && doc.length > 0 ? '' : ''
    const suffix = insertLine === 0 && !doc.startsWith('\n') ? '\n' : ''
    changes.push({
      from: insertPos,
      insert: `#import "${mod.filename}": ${exportName}\n${suffix}`,
    })
  }

  // Insert usage at cursor
  const cursor = view.state.selection.main.head
  const usageSnippet = `#${exportName}()`
  // Adjust cursor if import changes shift positions
  const importShift = changes.reduce((acc, c) => {
    const removed = (c.to ?? c.from) - c.from
    return acc + c.insert.length - removed
  }, 0)
  const adjustedCursor = cursor <= (changes[0]?.from ?? Infinity) ? cursor : cursor + importShift
  changes.push({ from: adjustedCursor, insert: usageSnippet })

  view.dispatch({ changes })
  view.focus()
}
</script>

<template>
  <div class="p-3">
    <label class="text-xs font-medium text-admin-muted mb-1.5 block">{{ t('editor.libraryBlock.library') }}</label>

    <div v-if="loading" class="text-xs text-admin-muted py-2">{{ t('editor.libraryBlock.loading') }}</div>
    <div v-else-if="modules.length === 0" class="text-xs text-admin-muted py-2">
      {{ t('editor.libraryBlock.noModules') }}
      <router-link to="/library" class="text-admin-accent hover:text-admin-accent">{{ t('editor.libraryBlock.createOne') }}</router-link>
    </div>
    <div v-else class="space-y-0.5">
      <div v-for="mod in modules" :key="mod.name">
        <!-- Module header -->
        <button
          class="w-full flex items-center gap-1.5 px-2 py-1.5 text-left rounded hover:bg-admin-accent-soft bg-transparent border-none cursor-pointer transition-colors"
          @click="toggle(mod.name)"
        >
          <div
            class="text-[10px] text-admin-muted transition-transform"
            :class="expanded.has(mod.name) ? 'i-carbon-chevron-down' : 'i-carbon-chevron-right'"
          ></div>
          <span class="text-xs font-medium text-admin-fg flex-1 truncate">{{ mod.filename }}</span>
          <span class="text-[10px] text-admin-muted">{{ mod.exports.length }}</span>
        </button>

        <!-- Exports list -->
        <div v-if="expanded.has(mod.name)" class="ml-4 space-y-0.5">
          <div v-if="mod.exports.length === 0" class="text-[10px] text-admin-muted px-2 py-1">
            {{ t('editor.libraryBlock.noExports') }}
          </div>
          <div
            v-for="exp in mod.exports"
            :key="exp"
            class="flex items-center gap-1 px-2 py-1 rounded hover:bg-admin-accent-soft group"
          >
            <span class="text-xs text-admin-muted flex-1 truncate font-mono">{{ exp }}</span>
            <button
              class="text-[10px] text-admin-accent hover:text-admin-accent bg-transparent border-none cursor-pointer opacity-0 group-hover:opacity-100 transition-opacity px-1"
              :title="t('editor.libraryBlock.insertImport')"
              @click="insertExport(mod, exp)"
            >
              <div class="i-carbon-add text-xs"></div>
            </button>
          </div>
        </div>
      </div>

      <!-- Manage link -->
      <div class="pt-1.5 mt-1.5 border-t border-admin-border">
        <router-link
          to="/library"
          class="text-[10px] text-admin-accent hover:text-admin-accent flex items-center gap-1"
        >
          <div class="i-carbon-launch text-xs"></div>
          {{ t('editor.libraryBlock.manageModules') }}
        </router-link>
      </div>
    </div>
  </div>
</template>
