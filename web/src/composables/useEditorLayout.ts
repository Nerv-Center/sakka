import { ref, computed } from 'vue'
import { EDITOR_BLOCKS, type BlockZone } from '@/editor/blocks'
import { STORAGE_KEYS } from '@/utils/storage-keys'

export interface BlockPlacement {
  key: string
  zone: BlockZone
  order: number
  visible: boolean
}

const STORAGE_KEY = STORAGE_KEYS.EDITOR_LAYOUT

// Module-level singleton
const placements = ref<BlockPlacement[]>(loadOrDefault())
const layoutEditMode = ref(false)

function loadOrDefault(): BlockPlacement[] {
  try {
    const raw = localStorage.getItem(STORAGE_KEY)
    if (raw) {
      const parsed = JSON.parse(raw) as BlockPlacement[]
      return mergeWithRegistry(parsed)
    }
  } catch { /* corrupt data — use defaults */ }
  return defaultPlacements()
}

function defaultPlacements(): BlockPlacement[] {
  return EDITOR_BLOCKS.map(b => ({
    key: b.key,
    zone: b.defaultZone,
    order: b.defaultOrder,
    visible: true,
  }))
}

/** Merge saved layout with current registry (handles added/removed blocks). */
function mergeWithRegistry(saved: BlockPlacement[]): BlockPlacement[] {
  const result: BlockPlacement[] = []
  for (const block of EDITOR_BLOCKS) {
    const existing = saved.find(s => s.key === block.key)
    if (existing) {
      const zone = block.allowedZones.includes(existing.zone)
        ? existing.zone : block.defaultZone
      result.push({ ...existing, zone })
    } else {
      result.push({
        key: block.key,
        zone: block.defaultZone,
        order: block.defaultOrder,
        visible: true,
      })
    }
  }
  return result
}

function persist() {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(placements.value))
  } catch { /* quota exceeded */ }
}

export function useEditorLayout() {
  const headerBlocks = computed(() =>
    placements.value
      .filter(p => p.zone === 'header' && p.visible)
      .sort((a, b) => a.order - b.order)
  )

  const panelBlocks = computed(() =>
    placements.value
      .filter(p => p.zone === 'panel' && p.visible)
      .sort((a, b) => a.order - b.order)
  )

  const allHeaderBlocks = computed(() =>
    placements.value.filter(p => p.zone === 'header').sort((a, b) => a.order - b.order)
  )

  const allPanelBlocks = computed(() =>
    placements.value.filter(p => p.zone === 'panel').sort((a, b) => a.order - b.order)
  )

  function moveBlock(key: string, toZone: BlockZone) {
    const def = EDITOR_BLOCKS.find(b => b.key === key)
    if (!def || !def.allowedZones.includes(toZone)) return

    const p = placements.value.find(p => p.key === key)
    if (!p) return

    // Place at end of target zone
    const maxOrder = Math.max(
      0,
      ...placements.value.filter(x => x.zone === toZone).map(x => x.order)
    )
    p.zone = toZone
    p.order = maxOrder + 1
    persist()
  }

  function toggleVisibility(key: string) {
    const def = EDITOR_BLOCKS.find(b => b.key === key)
    if (!def?.hideable) return

    const p = placements.value.find(p => p.key === key)
    if (!p) return
    p.visible = !p.visible
    persist()
  }

  function reorderBlock(key: string, targetZone: BlockZone, newIndex: number) {
    const def = EDITOR_BLOCKS.find(b => b.key === key)
    if (!def || !def.allowedZones.includes(targetZone)) return

    const p = placements.value.find(p => p.key === key)
    if (!p) return

    p.zone = targetZone

    // Rebuild order for the target zone
    const zoneBlocks = placements.value
      .filter(x => x.zone === targetZone && x.key !== key)
      .sort((a, b) => a.order - b.order)

    zoneBlocks.splice(newIndex, 0, p)
    zoneBlocks.forEach((bp, i) => { bp.order = i })
    persist()
  }

  function resetToDefaults() {
    placements.value = defaultPlacements()
    persist()
  }

  // --- Header drag/drop helpers ---
  let headerDragKey = ''

  function handleHeaderDragStart(key: string, e: DragEvent) {
    headerDragKey = key
    e.dataTransfer!.effectAllowed = 'move'
    e.dataTransfer!.setData('text/plain', key)
  }

  function handleHeaderDragOver(index: number, e: DragEvent) {
    if (!headerDragKey) return
    e.preventDefault()
    e.dataTransfer!.dropEffect = 'move'
  }

  function handleHeaderDrop(index: number) {
    if (!headerDragKey) return
    reorderBlock(headerDragKey, 'header', index)
    headerDragKey = ''
  }

  function handleHeaderDragEnd() {
    headerDragKey = ''
  }

  return {
    placements, headerBlocks, panelBlocks,
    allHeaderBlocks, allPanelBlocks,
    layoutEditMode, moveBlock, reorderBlock, toggleVisibility, resetToDefaults,
    handleHeaderDragStart, handleHeaderDragOver, handleHeaderDrop, handleHeaderDragEnd,
  }
}
