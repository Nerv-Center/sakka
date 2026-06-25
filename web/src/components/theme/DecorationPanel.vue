<script setup lang="ts">
import { ref, computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type {
  DecorationLayer, WallpaperLayer, FloatingLayer, GrainLayer, FilmPreset,
  BgSizePreset, BgPosition, BgRepeat, BgAttachment, BlendMode, LayerVisibility,
} from '@/types/decoration'

const { t } = useI18n()
import {
  createWallpaperLayer, createFloatingLayer, createGrainLayer,
  BG_POSITIONS, BLEND_MODES, FILM_PRESETS,
} from '@/types/decoration'
import MediaPickerModal from '@/components/MediaPickerModal.vue'
import RangeSlider from '@/components/ui/RangeSlider.vue'

const props = defineProps<{
  layers: DecorationLayer[]
  readOnly?: boolean
}>()

const emit = defineEmits<{
  'update:layers': [layers: DecorationLayer[]]
}>()

// --- Layer selection ---
const selectedId = ref<string | null>(null)
const selectedLayer = computed(() =>
  props.layers.find(l => l.id === selectedId.value) ?? null,
)

function selectLayer(id: string) {
  selectedId.value = selectedId.value === id ? null : id
}

// --- Media picker ---
const showMediaPicker = ref(false)

function onMediaSelect(url: string) {
  const filename = url.split('/').pop() ?? 'image'
  const id = crypto.randomUUID()
  const layer = createWallpaperLayer(id, url, filename)
  emit('update:layers', [...props.layers, layer])
  selectedId.value = id
}

const hasGrainLayer = computed(() => props.layers.some(l => l.placement === 'grain'))

function addGrainLayer() {
  if (hasGrainLayer.value) return // only one grain layer allowed
  const id = crypto.randomUUID()
  const layer = createGrainLayer(id)
  emit('update:layers', [...props.layers, layer])
  selectedId.value = id
  showMediaPicker.value = false
}

// --- Layer operations ---
function removeLayer(id: string) {
  emit('update:layers', props.layers.filter(l => l.id !== id))
  if (selectedId.value === id) selectedId.value = null
}

function toggleVisibility(id: string) {
  emit('update:layers', props.layers.map(l =>
    l.id === id ? { ...l, visible: !l.visible } : l,
  ))
}

function updateLayer(id: string, patch: Partial<DecorationLayer>) {
  emit('update:layers', props.layers.map(l =>
    l.id === id ? { ...l, ...patch } as DecorationLayer : l,
  ))
}

function switchPlacement(id: string, placement: 'wallpaper' | 'floating') {
  const layer = props.layers.find(l => l.id === id)
  if (!layer || layer.placement === placement) return

  let newLayer: DecorationLayer
  if (placement === 'wallpaper') {
    newLayer = createWallpaperLayer(layer.id, layer.url, layer.filename)
    newLayer.opacity = layer.opacity
    newLayer.blend = layer.blend
    newLayer.visibility = layer.visibility
    newLayer.visible = layer.visible
  } else {
    newLayer = createFloatingLayer(layer.id, layer.url, layer.filename)
    newLayer.opacity = layer.opacity
    newLayer.blend = layer.blend
    newLayer.visibility = layer.visibility
    newLayer.visible = layer.visible
  }

  emit('update:layers', props.layers.map(l => l.id === id ? newLayer : l))
}

// --- Drag to reorder ---
const dragIdx = ref<number | null>(null)

function onDragStart(idx: number, e: DragEvent) {
  dragIdx.value = idx
  if (e.dataTransfer) {
    e.dataTransfer.effectAllowed = 'move'
    e.dataTransfer.setData('text/plain', String(idx))
  }
}

function onDragOver(idx: number, e: DragEvent) {
  e.preventDefault()
  if (e.dataTransfer) e.dataTransfer.dropEffect = 'move'
}

function onDrop(idx: number) {
  if (dragIdx.value === null || dragIdx.value === idx) {
    dragIdx.value = null
    return
  }
  const layers = [...props.layers]
  const [moved] = layers.splice(dragIdx.value, 1) as [DecorationLayer]
  layers.splice(idx, 0, moved)
  emit('update:layers', layers)
  dragIdx.value = null
}

function onDragEnd() {
  dragIdx.value = null
}

// --- Helpers ---
function isWallpaper(l: DecorationLayer): l is WallpaperLayer {
  return l.placement === 'wallpaper'
}

function isFloating(l: DecorationLayer): l is FloatingLayer {
  return l.placement === 'floating'
}

function isGrain(l: DecorationLayer): l is GrainLayer {
  return l.placement === 'grain'
}
</script>

<template>
  <div class="deco-panel">
    <!-- Layer list -->
    <div v-if="layers.length > 0" class="deco-layers">
      <div
        v-for="(layer, idx) in layers"
        :key="layer.id"
        class="deco-layer"
        :class="{
          'deco-layer-selected': selectedId === layer.id,
          'deco-layer-hidden': !layer.visible,
        }"
        @dragover="onDragOver(idx, $event)"
        @drop="onDrop(idx)"
      >
        <!-- Layer header (draggable for reorder) -->
        <div
          class="deco-layer-header"
          draggable="true"
          @dragstart="onDragStart(idx, $event)"
          @dragend="onDragEnd"
          @click="selectLayer(layer.id)"
        >
          <span class="deco-drag" :title="t('theme.decorationPanel.dragToReorder')">&#9776;</span>
          <img
            v-if="layer.placement !== 'grain'"
            class="deco-thumb"
            :src="layer.url"
            alt=""
          >
          <div v-else class="deco-thumb deco-thumb-grain" :title="t('theme.decorationPanel.filmGrain')">
            <span style="font-size:16px;opacity:0.6;">&#9619;</span>
          </div>
          <div class="deco-layer-info">
            <div class="deco-layer-name">{{ layer.filename }}</div>
            <div class="deco-layer-meta">
              <span
                class="deco-badge"
                :class="{
                  'deco-badge-wall': layer.placement === 'wallpaper',
                  'deco-badge-float': layer.placement === 'floating',
                  'deco-badge-grain': layer.placement === 'grain',
                }"
              >{{ layer.placement === 'grain' ? 'grain' : layer.placement }}</span>
              <span class="deco-vis-pill">
                <span
                  class="deco-vis-dot"
                  :class="{
                    'deco-vis-light': layer.visibility === 'light',
                    'deco-vis-dark': layer.visibility === 'dark',
                    'deco-vis-both': layer.visibility === 'both',
                  }"
                ></span>
                {{ layer.visibility === 'both' ? t('theme.decorationPanel.visBoth') : layer.visibility === 'light' ? t('theme.decorationPanel.visLight') : t('theme.decorationPanel.visDark') }}
              </span>
            </div>
          </div>
          <div class="deco-layer-actions">
            <button
              class="deco-action-btn"
              :title="layer.visible ? t('theme.decorationPanel.hide') : t('theme.decorationPanel.show')"
              @click.stop="toggleVisibility(layer.id)"
            >
              <div :class="layer.visible ? 'i-carbon-view' : 'i-carbon-view-off'" class="text-xs"></div>
            </button>
            <button
              v-if="!readOnly"
              class="deco-action-btn"
              :title="t('theme.decorationPanel.remove')"
              @click.stop="removeLayer(layer.id)"
            >
              <div class="i-carbon-close text-xs"></div>
            </button>
          </div>
        </div>

        <!-- Expanded controls -->
        <div v-if="selectedId === layer.id" class="deco-controls">
          <!-- Placement toggle (not for grain) -->
          <label v-if="layer.placement !== 'grain'" class="deco-sublabel">{{ t('theme.decorationPanel.placement') }}</label>
          <div v-if="layer.placement !== 'grain'" class="deco-segmented mb-2">
            <button
              class="deco-seg-btn"
              :class="{ 'deco-seg-active': layer.placement === 'wallpaper' }"
              :disabled="readOnly"
              @click="switchPlacement(layer.id, 'wallpaper')"
            >{{ t('theme.decorationPanel.wallpaper') }}</button>
            <button
              class="deco-seg-btn"
              :class="{ 'deco-seg-active': layer.placement === 'floating' }"
              :disabled="readOnly"
              @click="switchPlacement(layer.id, 'floating')"
            >{{ t('theme.decorationPanel.floating') }}</button>
          </div>

          <!-- ═══ Wallpaper controls ═══ -->
          <template v-if="isWallpaper(layer)">
            <label class="deco-sublabel">{{ t('theme.decorationPanel.size') }}</label>
            <div class="deco-segmented mb-2">
              <button
                v-for="s in (['cover', 'contain', 'auto', 'custom'] as const)"
                :key="s"
                :disabled="readOnly"
                class="deco-seg-btn"
                :class="{
                  'deco-seg-active': layer.size === s
                    || (s === 'custom' && !['cover', 'contain', 'auto'].includes(layer.size))
                }"
                @click="updateLayer(layer.id, { size: s } as Partial<WallpaperLayer>)"
              >{{ s }}</button>
            </div>

            <label class="deco-sublabel">{{ t('theme.decorationPanel.position') }}</label>
            <div class="deco-pos-row mb-2">
              <div class="deco-pos-grid">
                <button
                  v-for="pos in BG_POSITIONS"
                  :key="pos"
                  class="deco-pos-dot"
                  :class="{ 'deco-pos-active': layer.position === pos }"
                  :disabled="readOnly"
                  :title="pos"
                  @click="updateLayer(layer.id, { position: pos } as Partial<WallpaperLayer>)"
                ></button>
              </div>
              <span class="text-xs text-admin-muted">{{ layer.position }}</span>
            </div>

            <label class="deco-sublabel">{{ t('theme.decorationPanel.repeat') }}</label>
            <div class="deco-segmented mb-2">
              <button
                v-for="r in [{ v: 'no-repeat', l: t('theme.decorationPanel.repeatNone') }, { v: 'repeat', l: t('theme.decorationPanel.repeatAll') }, { v: 'repeat-x', l: 'X' }, { v: 'repeat-y', l: 'Y' }]"
                :key="r.v"
                :disabled="readOnly"
                class="deco-seg-btn"
                :class="{ 'deco-seg-active': layer.repeat === r.v }"
                @click="updateLayer(layer.id, { repeat: r.v } as Partial<WallpaperLayer>)"
              >{{ r.l }}</button>
            </div>

            <label class="deco-sublabel">{{ t('theme.decorationPanel.attachment') }}</label>
            <div class="deco-segmented mb-2">
              <button
                v-for="a in (['scroll', 'fixed'] as const)"
                :key="a"
                :disabled="readOnly"
                class="deco-seg-btn"
                :class="{ 'deco-seg-active': layer.attachment === a }"
                @click="updateLayer(layer.id, { attachment: a } as Partial<WallpaperLayer>)"
              >{{ a }}</button>
            </div>
          </template>

          <!-- ═══ Floating controls ═══ -->
          <template v-if="isFloating(layer)">
            <div class="flex gap-1 mb-2">
              <RangeSlider
                :model-value="layer.x"
                :min="-50" :max="150" :step="1"
                label="X" unit="%"
                :default-value="5"
                :snaps="[0, 50, 100]"
                :disabled="readOnly"
                compact
                @update:model-value="updateLayer(layer.id, { x: $event } as Partial<FloatingLayer>)"
              />
              <RangeSlider
                :model-value="layer.y"
                :min="-50" :max="150" :step="1"
                label="Y" unit="%"
                :default-value="50"
                :snaps="[0, 50, 100]"
                :disabled="readOnly"
                compact
                @update:model-value="updateLayer(layer.id, { y: $event } as Partial<FloatingLayer>)"
              />
            </div>

            <RangeSlider
              :model-value="layer.width"
              :min="50" :max="800" :step="10"
              label="Width" unit="px"
              :default-value="300"
              :disabled="readOnly"
              class="mb-2"
              @update:model-value="updateLayer(layer.id, { width: $event } as Partial<FloatingLayer>)"
            />

            <RangeSlider
              :model-value="layer.scale"
              :min="0" :max="3" :step="0.05"
              label="Scale" unit="x"
              :default-value="1"
              :snaps="[0.5, 1, 1.5, 2]"
              :disabled="readOnly"
              class="mb-2"
              @update:model-value="updateLayer(layer.id, { scale: $event } as Partial<FloatingLayer>)"
            />

            <RangeSlider
              :model-value="layer.rotate"
              :min="-180" :max="180" :step="1"
              label="Rotation" unit="deg"
              :default-value="0"
              :snaps="[-90, 0, 90, 180]"
              :disabled="readOnly"
              class="mb-2"
              @update:model-value="updateLayer(layer.id, { rotate: $event } as Partial<FloatingLayer>)"
            />
          </template>

          <!-- ═══ Grain controls ═══ -->
          <template v-if="isGrain(layer)">
            <label class="deco-sublabel">{{ t('theme.decorationPanel.filmFilter') }}</label>
            <select :value="layer.filmPreset || 'none'" :disabled="readOnly" class="deco-select mb-2"
              @change="updateLayer(layer.id, { filmPreset: ($event.target as HTMLSelectElement).value as FilmPreset } as Partial<GrainLayer>)"
            >
              <option value="none">{{ t('theme.decorationPanel.filmNone') }}</option>
              <option value="bw">{{ t('theme.decorationPanel.filmBw') }}</option>
              <option value="desaturated">{{ t('theme.decorationPanel.filmDesaturated') }}</option>
              <option value="warm">{{ t('theme.decorationPanel.filmWarm') }}</option>
              <option value="cool">{{ t('theme.decorationPanel.filmCool') }}</option>
              <option value="faded">{{ t('theme.decorationPanel.filmFaded') }}</option>
            </select>
            <RangeSlider :model-value="layer.grain" :min="0" :max="100" :step="5"
              label="Intensity" unit="%" :default-value="40" :disabled="readOnly" class="mb-2"
              @update:model-value="updateLayer(layer.id, { grain: $event } as Partial<GrainLayer>)"
            />
            <RangeSlider :model-value="layer.grainSize" :min="1" :max="4" :step="1"
              label="Grain Size" unit="px" :default-value="1" :disabled="readOnly" class="mb-2"
              @update:model-value="updateLayer(layer.id, { grainSize: $event } as Partial<GrainLayer>)"
            />
            <label class="deco-sublabel">{{ t('theme.decorationPanel.speed') }}</label>
            <div class="deco-segmented mb-2">
              <button v-for="s in ['still', 'slow', 'normal', 'fast']" :key="s" :disabled="readOnly"
                class="deco-seg-btn" :class="{ 'deco-seg-active': layer.speed === s }"
                @click="updateLayer(layer.id, { speed: s } as Partial<GrainLayer>)"
              >{{ s }}</button>
            </div>
            <label class="deco-sublabel">{{ t('theme.decorationPanel.color') }}</label>
            <div class="deco-segmented mb-2">
              <button v-for="c in ['mono', 'chromatic', 'sepia']" :key="c" :disabled="readOnly"
                class="deco-seg-btn" :class="{ 'deco-seg-active': layer.colorMode === c }"
                @click="updateLayer(layer.id, { colorMode: c } as Partial<GrainLayer>)"
              >{{ c }}</button>
            </div>
            <RangeSlider :model-value="layer.vignette" :min="0" :max="100" :step="5"
              label="Vignette" unit="%" :default-value="0" :disabled="readOnly" class="mb-2"
              @update:model-value="updateLayer(layer.id, { vignette: $event } as Partial<GrainLayer>)"
            />
            <RangeSlider :model-value="layer.flicker" :min="0" :max="50" :step="5"
              label="Flicker" unit="%" :default-value="0" :disabled="readOnly" class="mb-2"
              @update:model-value="updateLayer(layer.id, { flicker: $event } as Partial<GrainLayer>)"
            />
            <label class="deco-sublabel">{{ t('theme.decorationPanel.brightnessGrain') }}</label>
            <select :value="layer.brightnessGrain" :disabled="readOnly" class="deco-select mb-2"
              @change="updateLayer(layer.id, { brightnessGrain: ($event.target as HTMLSelectElement).value } as Partial<GrainLayer>)"
            >
              <option value="off">{{ t('theme.decorationPanel.brightnessGrainOff') }}</option>
              <option value="shadows">{{ t('theme.decorationPanel.brightnessGrainShadows') }}</option>
              <option value="highlights">{{ t('theme.decorationPanel.brightnessGrainHighlights') }}</option>
            </select>
          </template>

          <!-- ═══ Shared controls (all modes) ═══ -->
          <RangeSlider
            :model-value="layer.opacity"
            :min="0" :max="100" :step="1"
            label="Opacity" unit="%"
            :default-value="100"
            :snaps="[0, 25, 50, 75, 100]"
            :disabled="readOnly"
            class="mb-2"
            @update:model-value="updateLayer(layer.id, { opacity: $event })"
          />

          <label class="deco-sublabel">{{ t('theme.decorationPanel.blendMode') }}</label>
          <select
            :value="layer.blend"
            :disabled="readOnly"
            class="deco-select mb-2"
            @change="updateLayer(layer.id, { blend: ($event.target as HTMLSelectElement).value as BlendMode })"
          >
            <option v-for="bm in BLEND_MODES" :key="bm.value" :value="bm.value">{{ bm.label }}</option>
          </select>

          <label class="deco-sublabel">{{ t('theme.decorationPanel.visibility') }}</label>
          <div class="deco-segmented mb-2">
            <button
              v-for="vis in (['both', 'light', 'dark'] as const)"
              :key="vis"
              :disabled="readOnly"
              class="deco-seg-btn"
              :class="{ 'deco-seg-active': layer.visibility === vis }"
              @click="updateLayer(layer.id, { visibility: vis })"
            >{{ vis === 'both' ? t('theme.decorationPanel.visBoth') : vis === 'light' ? t('theme.decorationPanel.visLightOnly') : t('theme.decorationPanel.visDarkOnly') }}</button>
          </div>
        </div>
      </div>
    </div>

    <!-- Empty state -->
    <div v-else class="deco-empty">
      <div class="i-carbon-image text-2xl text-admin-muted mb-1"></div>
      <div class="text-xs text-admin-muted mb-1">{{ t('theme.decorationPanel.noLayers') }}</div>
      <div class="text-xs text-admin-muted mb-3 leading-relaxed px-2 text-center">
        {{ t('theme.decorationPanel.noLayersHint') }}
      </div>
    </div>

    <!-- Add button -->
    <button
      v-if="!readOnly"
      class="deco-add-btn"
      @click="showMediaPicker = true"
    >{{ t('theme.decorationPanel.addImageLayer') }}</button>
    <button
      v-if="!readOnly"
      class="deco-add-btn"
      :disabled="hasGrainLayer"
      @click="addGrainLayer"
    >{{ t('theme.decorationPanel.addGrainLayer') }}</button>

    <!-- Media picker -->
    <MediaPickerModal
      v-if="showMediaPicker"
      @select="onMediaSelect"
      @close="showMediaPicker = false"
    />
  </div>
</template>

<style scoped>
.deco-panel {
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
}

/* ── Layer list ── */
.deco-layers {
  display: flex;
  flex-direction: column;
  gap: 0.35rem;
}

.deco-layer {
  border: 1px solid var(--admin-border);
  border-radius: 6px;
  background: var(--admin-surface);
  overflow: hidden;
  transition: border-color 0.15s;
}
.deco-layer:hover { border-color: var(--admin-accent); }
.deco-layer-selected { border-color: var(--admin-accent); }
.deco-layer-hidden { opacity: 0.5; }

/* ── Layer header ── */
.deco-layer-header {
  display: flex;
  align-items: center;
  gap: 0.4rem;
  padding: 0.4rem 0.5rem;
  cursor: pointer;
  background: var(--admin-surface);
  border-bottom: 1px solid transparent;
}
.deco-layer-selected .deco-layer-header {
  border-bottom-color: var(--admin-bg);
}

.deco-drag {
  color: var(--admin-border);
  font-size: 0.7rem;
  cursor: grab;
  flex-shrink: 0;
  user-select: none;
}

.deco-thumb {
  width: 28px;
  height: 28px;
  border-radius: 4px;
  object-fit: cover;
  border: 1px solid var(--admin-border);
  flex-shrink: 0;
}

.deco-layer-info {
  flex: 1;
  min-width: 0;
}

.deco-layer-name {
  font-size: 0.65rem;
  font-weight: 500;
  color: var(--admin-fg);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.deco-layer-meta {
  display: flex;
  align-items: center;
  gap: 0.35rem;
  margin-top: 0.1rem;
}

.deco-badge {
  font-size: 0.5rem;
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.05em;
  padding: 0.1rem 0.35rem;
  border-radius: 3px;
}
.deco-badge-wall { background: #dbeafe; color: #1d4ed8; }
.deco-badge-float { background: #fce7f3; color: #be185d; }
.deco-badge-grain { background: var(--admin-bg); color: var(--admin-muted); }
.deco-thumb-grain { display: flex; align-items: center; justify-content: center; background: #1a1a1a; } /* theme-token-allow: grain effect preview thumbnail */

.deco-vis-pill {
  display: inline-flex;
  align-items: center;
  gap: 0.2rem;
  font-size: 0.5rem;
  padding: 0.1rem 0.35rem;
  border-radius: 10px;
  border: 1px solid var(--admin-border);
  color: var(--admin-muted);
}

.deco-vis-dot {
  width: 5px;
  height: 5px;
  border-radius: 50%;
}
.deco-vis-light { background: #fbbf24; }
.deco-vis-dark { background: #6366f1; } /* theme-token-allow: semantic colour — indigo dot encodes "dark-mode only" visibility state */
.deco-vis-both { background: linear-gradient(135deg, #fbbf24 50%, #6366f1 50%); } /* theme-token-allow: half-amber/half-indigo encodes the "both modes" visibility state */

.deco-layer-actions {
  display: flex;
  gap: 0.15rem;
  align-items: center;
}

.deco-action-btn {
  width: 22px;
  height: 22px;
  border: none;
  background: none;
  cursor: pointer;
  color: var(--admin-border);
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: 3px;
}
.deco-action-btn:hover { color: var(--admin-muted); background: var(--admin-bg); }

/* ── Expanded controls ── */
.deco-controls {
  padding: 0.5rem;
}

.deco-sublabel {
  font-size: 0.62rem;
  color: var(--admin-muted);
  display: block;
  margin-bottom: 0.2rem;
}

.deco-val {
  color: var(--admin-muted);
  margin-left: 0.25rem;
}

.deco-row-between {
  display: flex;
  justify-content: space-between;
  align-items: center;
  margin-bottom: 0.2rem;
}

.deco-segmented {
  display: flex;
  border: 1px solid var(--admin-border);
  border-radius: 6px;
  overflow: hidden;
}

.deco-seg-btn {
  flex: 1;
  padding: 0.3rem 0.15rem;
  font-size: 0.6rem;
  border: none;
  cursor: pointer;
  background: var(--admin-surface);
  color: var(--admin-muted);
  text-align: center;
  text-transform: capitalize;
  transition: all 0.15s;
}
.deco-seg-btn:hover { background: var(--admin-bg); color: var(--admin-muted); }
.deco-seg-active {
  background: var(--admin-accent-soft);
  color: var(--admin-accent);
  font-weight: 500;
}

.deco-select {
  width: 100%;
  padding: 0.3rem 0.5rem;
  font-size: 0.7rem;
  border: 1px solid var(--admin-border);
  border-radius: 4px;
  outline: none;
  background: var(--admin-surface);
}
.deco-select:focus { border-color: var(--admin-accent); }

/* ── Position grid ── */
.deco-pos-row {
  display: flex;
  align-items: center;
  gap: 0.75rem;
}

.deco-pos-grid {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 3px;
  width: 72px;
}

.deco-pos-dot {
  width: 22px;
  height: 22px;
  border-radius: 4px;
  border: 1px solid var(--admin-border);
  background: var(--admin-surface);
  cursor: pointer;
  display: flex;
  align-items: center;
  justify-content: center;
  transition: all 0.1s;
  padding: 0;
}
.deco-pos-dot:hover { border-color: var(--admin-accent); background: var(--admin-accent-soft); }
.deco-pos-active { border-color: var(--admin-accent); background: var(--admin-accent-soft); }
.deco-pos-active::after {
  content: '';
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--admin-accent);
}

/* ── Empty state ── */
.deco-empty {
  display: flex;
  flex-direction: column;
  align-items: center;
  padding: 1.5rem 0.5rem;
}

/* ── Add button ── */
.deco-add-btn {
  width: 100%;
  padding: 0.5rem;
  border: 1px dashed var(--admin-border);
  border-radius: 6px;
  background: none;
  cursor: pointer;
  font-size: 0.65rem;
  color: var(--admin-muted);
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 0.3rem;
  transition: all 0.15s;
}
.deco-add-btn:hover {
  border-color: var(--admin-accent);
  color: var(--admin-accent);
  background: var(--admin-accent-soft);
}
</style>
