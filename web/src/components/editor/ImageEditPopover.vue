<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { MediaParams } from '@/editor/mediaParams'
import RangeSlider from '@/components/ui/RangeSlider.vue'

const { t } = useI18n()

const props = defineProps<{
  params: MediaParams
  /** Position (top/left in px relative to the preview container) */
  top: number
  left: number
  /** The page takes no input. The popover is not inside it, so it needs its own mark. */
  inert?: boolean
}>()

const emit = defineEmits<{
  update: [params: MediaParams]
  close: []
}>()

// Each control changes its own argument; selecting an image never edits source.
function field(key: 'fit' | 'scaling' | 'align', fallback: string) {
  return computed({
    get: () => props.params[key] ?? fallback,
    set: (value: string) => emit('update', { filename: props.params.filename, [key]: value }),
  })
}
const fit = field('fit', 'cover')
const scaling = field('scaling', 'smooth')
const align = field('align', 'left')
const width = computed({
  get: () => parseFloat(props.params.width ?? '100'),
  set: (value: number) => emit('update', { filename: props.params.filename, width: value + '%' }),
})
const height = computed({
  get: () => !props.params.height || props.params.height === 'auto' ? 0 : parseFloat(props.params.height),
  set: (value: number) => emit('update', { filename: props.params.filename, height: value === 0 ? 'auto' : value + 'pt' }),
})
// Clamp popover position to stay within viewport
const clampedTop = computed(() => Math.max(8, Math.min(props.top, (typeof window !== 'undefined' ? window.innerHeight : 800) - 420)))
const clampedLeft = computed(() => Math.max(8, Math.min(props.left, (typeof window !== 'undefined' ? window.innerWidth : 600) - 300)))


</script>

<template>
  <Teleport to="body">
  <div
    :inert="inert || undefined"
    class="fixed z-[9999] bg-admin-surface border border-admin-border rounded-xl shadow-xl overflow-hidden"
    style="width: 280px; max-height: 80vh; overflow-y: auto"
    :style="{ top: clampedTop + 'px', left: clampedLeft + 'px' }"
  >
    <!-- Header -->
    <div class="flex items-center px-3 py-2 border-b border-admin-border bg-admin-bg">
      <span class="text-xs font-medium text-admin-muted truncate flex-1">{{ params.filename }}</span>
      <button
        class="w-5 h-5 flex items-center justify-center rounded text-admin-muted hover:text-admin-fg hover:bg-admin-accent-soft bg-transparent border-none cursor-pointer"
        @click="emit('close')"
      >
        <div class="i-carbon-close text-xs"></div>
      </button>
    </div>

    <!-- Controls -->
    <div class="p-3 space-y-3">
      <!-- Align -->
      <div class="flex items-center justify-between">
        <span class="text-xs text-admin-muted">{{ t('editor.imageEditPopover.align') }}</span>
        <div class="flex rounded-md border border-admin-border overflow-hidden">
          <button v-for="a in ['left', 'center', 'right']" :key="a"
            class="px-2.5 py-1 text-[10px] border-none cursor-pointer transition-colors capitalize"
            :class="[
              align === a ? 'bg-admin-accent-soft text-admin-accent-text font-medium' : 'bg-admin-surface text-admin-muted hover:bg-admin-accent-soft',
              a !== 'left' ? 'border-l border-admin-border' : '',
            ]"
            @click="align = a"
          >{{ a }}</button>
        </div>
      </div>

      <!-- Fit -->
      <div class="flex items-center justify-between">
        <span class="text-xs text-admin-muted">{{ t('editor.imageEditPopover.fit') }}</span>
        <div class="flex rounded-md border border-admin-border overflow-hidden">
          <button v-for="f in ['cover', 'contain', 'stretch']" :key="f"
            class="px-2 py-1 text-[10px] border-none cursor-pointer transition-colors capitalize"
            :class="[
              fit === f ? 'bg-admin-accent-soft text-admin-accent-text font-medium' : 'bg-admin-surface text-admin-muted hover:bg-admin-accent-soft',
              f !== 'cover' ? 'border-l border-admin-border' : '',
            ]"
            @click="fit = f"
          >{{ f }}</button>
        </div>
      </div>

      <!-- Width -->
      <RangeSlider
        :model-value="width"
        :min="10" :max="100" :step="5"
        label="Width" unit="%"
        :default-value="100"
        :snaps="[25, 50, 75, 100]"
        @update:model-value="width = $event"
      />

      <!-- Height -->
      <RangeSlider
        :model-value="height"
        :min="0" :max="800" :step="10"
        label="Height" unit="pt"
        :default-value="0"
        :snaps="[0, 200, 400, 600]"
        @update:model-value="height = $event"
      />

      <!-- Scaling -->
      <div class="flex items-center justify-between">
        <span class="text-xs text-admin-muted">{{ t('editor.imageEditPopover.scaling') }}</span>
        <div class="flex rounded-md border border-admin-border overflow-hidden">
          <button v-for="s in ['smooth', 'pixelated']" :key="s"
            class="px-2.5 py-1 text-[10px] border-none cursor-pointer transition-colors capitalize"
            :class="[
              scaling === s ? 'bg-admin-accent-soft text-admin-accent-text font-medium' : 'bg-admin-surface text-admin-muted hover:bg-admin-accent-soft',
              s !== 'smooth' ? 'border-l border-admin-border' : '',
            ]"
            @click="scaling = s"
          >{{ s }}</button>
        </div>
      </div>
    </div>

    <!-- Source preview -->
    <div class="px-3 py-2 bg-[#1e1e2e] text-[10px] font-mono text-[#cdd6f4] border-t border-[#313244] overflow-x-auto whitespace-nowrap">
      <span class="text-[#89b4fa]">#media</span>(<span class="text-[#a6e3a1]">"{{ params.filename }}"</span><template v-if="align !== 'left'">, <span class="text-[#fab387]">align:</span> <span class="text-[#cba6f7]">{{ align }}</span></template><template v-if="width !== 100">, <span class="text-[#fab387]">width:</span> {{ width }}%</template><template v-if="height > 0">, <span class="text-[#fab387]">height:</span> {{ height }}pt</template><template v-if="fit !== 'cover'">, <span class="text-[#fab387]">fit:</span> <span class="text-[#a6e3a1]">"{{ fit }}"</span></template><template v-if="scaling === 'pixelated'">, <span class="text-[#fab387]">scaling:</span> <span class="text-[#a6e3a1]">"pixelated"</span></template>)
    </div>
  </div>
  </Teleport>
</template>
