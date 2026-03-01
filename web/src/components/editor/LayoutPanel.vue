<script setup lang="ts">
import { ref } from 'vue'
import { useEditorLayout } from '../../composables/useEditorLayout'
import { EDITOR_BLOCKS, type BlockZone } from '../../editor/blocks'

const {
  allHeaderBlocks, allPanelBlocks,
  reorderBlock, toggleVisibility, resetToDefaults,
} = useEditorLayout()

function getBlockDef(key: string) {
  return EDITOR_BLOCKS.find(b => b.key === key)
}

// Drag state
const dragKey = ref('')
const dragOverZone = ref<BlockZone | null>(null)
const dragOverIndex = ref(-1)

function onDragStart(key: string, e: DragEvent) {
  dragKey.value = key
  e.dataTransfer!.effectAllowed = 'move'
  e.dataTransfer!.setData('text/plain', key)
}

function onDragOver(zone: BlockZone, index: number, e: DragEvent) {
  if (!dragKey.value) return

  const def = getBlockDef(dragKey.value)
  if (!def || !def.allowedZones.includes(zone)) {
    e.dataTransfer!.dropEffect = 'none'
    return
  }

  e.preventDefault()
  e.dataTransfer!.dropEffect = 'move'
  dragOverZone.value = zone
  dragOverIndex.value = index
}

function onDragOverEmpty(zone: BlockZone, e: DragEvent) {
  if (!dragKey.value) return

  const def = getBlockDef(dragKey.value)
  if (!def || !def.allowedZones.includes(zone)) {
    e.dataTransfer!.dropEffect = 'none'
    return
  }

  e.preventDefault()
  e.dataTransfer!.dropEffect = 'move'
  dragOverZone.value = zone
  dragOverIndex.value = 0
}

function onDrop(zone: BlockZone, index: number, e: DragEvent) {
  e.preventDefault()
  if (!dragKey.value) return
  reorderBlock(dragKey.value, zone, index)
  clearDrag()
}

function onDropEmpty(zone: BlockZone, e: DragEvent) {
  e.preventDefault()
  if (!dragKey.value) return
  reorderBlock(dragKey.value, zone, 0)
  clearDrag()
}

function onDragEnd() {
  clearDrag()
}

function clearDrag() {
  dragKey.value = ''
  dragOverZone.value = null
  dragOverIndex.value = -1
}

function canDropInZone(zone: BlockZone): boolean {
  if (!dragKey.value) return false
  const def = getBlockDef(dragKey.value)
  return !!def && def.allowedZones.includes(zone)
}
</script>

<template>
  <div class="flex flex-col h-full">
    <div class="px-3 py-1.5 border-b border-gray-100 text-xs text-gray-400 shrink-0">
      Layout
    </div>

    <div class="flex-1 overflow-y-auto p-3 space-y-4">
      <!-- Header zone -->
      <div>
        <div class="text-[10px] text-gray-400 uppercase tracking-wide mb-2">Header</div>

        <div
          v-if="allHeaderBlocks.length === 0"
          class="border-2 border-dashed border-gray-200 rounded-lg p-4 text-center text-xs text-gray-400"
          :class="dragKey && canDropInZone('header') ? 'border-indigo-300 bg-indigo-50/30' : ''"
          @dragover="onDragOverEmpty('header', $event)"
          @drop="onDropEmpty('header', $event)"
        >
          Drop blocks here
        </div>

        <div v-else class="space-y-0.5">
          <div
            v-for="(bp, index) in allHeaderBlocks"
            :key="bp.key"
            class="flex items-center gap-2 px-2 py-1.5 rounded-md transition-all select-none"
            :class="[
              bp.visible ? 'bg-white' : 'bg-gray-50 opacity-50',
              dragOverZone === 'header' && dragOverIndex === index ? 'ring-2 ring-indigo-400 ring-offset-1' : '',
              dragKey === bp.key ? 'opacity-30' : '',
            ]"
            draggable="true"
            @dragstart="onDragStart(bp.key, $event)"
            @dragover="onDragOver('header', index, $event)"
            @drop="onDrop('header', index, $event)"
            @dragend="onDragEnd"
          >
            <div class="cursor-grab text-gray-300 hover:text-gray-500 shrink-0">
              <div class="i-carbon-draggable text-sm"></div>
            </div>
            <div :class="getBlockDef(bp.key)?.icon" class="text-sm text-gray-400 shrink-0"></div>
            <span class="text-xs text-gray-700 flex-1">{{ getBlockDef(bp.key)?.label }}</span>
            <button
              v-if="getBlockDef(bp.key)?.hideable"
              class="p-0.5 bg-transparent border-none cursor-pointer text-gray-300 hover:text-gray-500 transition-colors"
              @click.stop="toggleVisibility(bp.key)"
              :title="bp.visible ? 'Hide' : 'Show'"
            >
              <div :class="bp.visible ? 'i-carbon-view' : 'i-carbon-view-off'" class="text-sm"></div>
            </button>
            <div
              v-else
              class="p-0.5 text-gray-200"
              title="Required"
            >
              <div class="i-carbon-locked text-sm"></div>
            </div>
          </div>
        </div>
      </div>

      <!-- Panel zone -->
      <div>
        <div class="text-[10px] text-gray-400 uppercase tracking-wide mb-2">Panel</div>

        <div
          v-if="allPanelBlocks.length === 0"
          class="border-2 border-dashed border-gray-200 rounded-lg p-4 text-center text-xs text-gray-400"
          :class="dragKey && canDropInZone('panel') ? 'border-indigo-300 bg-indigo-50/30' : ''"
          @dragover="onDragOverEmpty('panel', $event)"
          @drop="onDropEmpty('panel', $event)"
        >
          Drop blocks here
        </div>

        <div v-else class="space-y-0.5">
          <div
            v-for="(bp, index) in allPanelBlocks"
            :key="bp.key"
            class="flex items-center gap-2 px-2 py-1.5 rounded-md transition-all select-none"
            :class="[
              bp.visible ? 'bg-white' : 'bg-gray-50 opacity-50',
              dragOverZone === 'panel' && dragOverIndex === index ? 'ring-2 ring-indigo-400 ring-offset-1' : '',
              dragKey === bp.key ? 'opacity-30' : '',
            ]"
            draggable="true"
            @dragstart="onDragStart(bp.key, $event)"
            @dragover="onDragOver('panel', index, $event)"
            @drop="onDrop('panel', index, $event)"
            @dragend="onDragEnd"
          >
            <div class="cursor-grab text-gray-300 hover:text-gray-500 shrink-0">
              <div class="i-carbon-draggable text-sm"></div>
            </div>
            <div :class="getBlockDef(bp.key)?.icon" class="text-sm text-gray-400 shrink-0"></div>
            <span class="text-xs text-gray-700 flex-1">{{ getBlockDef(bp.key)?.label }}</span>
            <button
              v-if="getBlockDef(bp.key)?.hideable"
              class="p-0.5 bg-transparent border-none cursor-pointer text-gray-300 hover:text-gray-500 transition-colors"
              @click.stop="toggleVisibility(bp.key)"
              :title="bp.visible ? 'Hide' : 'Show'"
            >
              <div :class="bp.visible ? 'i-carbon-view' : 'i-carbon-view-off'" class="text-sm"></div>
            </button>
            <div
              v-else
              class="p-0.5 text-gray-200"
              title="Required"
            >
              <div class="i-carbon-locked text-sm"></div>
            </div>
          </div>
        </div>
      </div>
    </div>

    <!-- Reset button -->
    <div class="px-3 py-2 border-t border-gray-100 shrink-0">
      <button
        class="w-full text-xs px-3 py-1.5 rounded-md border border-gray-200 text-gray-500 bg-white hover:bg-gray-50 cursor-pointer transition-colors"
        @click="resetToDefaults"
      >
        Reset to defaults
      </button>
    </div>
  </div>
</template>
