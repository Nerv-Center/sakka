<script setup lang="ts">
import { ref, watch, computed } from 'vue'
import type { MediaParams } from '@/editor/mediaParams'

const props = defineProps<{
  params: MediaParams
  /** Position (top/left in px relative to the preview container) */
  top: number
  left: number
}>()

const emit = defineEmits<{
  update: [params: MediaParams]
  close: []
}>()

// Local copies for reactive editing
const fit = ref(props.params.fit || 'cover')
const width = ref(parseInt(props.params.width ?? '100', 10))
const height = ref(props.params.height === 'auto' || !props.params.height ? 0 : parseInt(props.params.height, 10))
const scaling = ref(props.params.scaling || 'smooth')
const align = ref(props.params.align || 'left')

const heightDisplay = computed(() => height.value === 0 ? 'auto' : height.value + 'pt')

// Clamp popover position to stay within viewport
const clampedTop = computed(() => Math.max(8, Math.min(props.top, (typeof window !== 'undefined' ? window.innerHeight : 800) - 420)))
const clampedLeft = computed(() => Math.max(8, Math.min(props.left, (typeof window !== 'undefined' ? window.innerWidth : 600) - 300)))

// Emit on any change
function emitUpdate() {
  const updated: MediaParams = {
    filename: props.params.filename,
    align: align.value !== 'left' ? align.value : undefined,
    width: width.value + '%',
    height: height.value === 0 ? 'auto' : height.value + 'pt',
    fit: fit.value,
    scaling: scaling.value !== 'smooth' ? scaling.value : undefined,
    alt: props.params.alt,
  }
  emit('update', updated)
}

watch([fit, width, height, scaling, align], emitUpdate)
</script>

<template>
  <Teleport to="body">
  <div
    class="fixed z-[9999] bg-white border border-gray-200 rounded-xl shadow-xl overflow-hidden"
    style="width: 280px; max-height: 80vh; overflow-y: auto"
    :style="{ top: clampedTop + 'px', left: clampedLeft + 'px' }"
  >
    <!-- Header -->
    <div class="flex items-center px-3 py-2 border-b border-gray-100 bg-gray-50/50">
      <span class="text-xs font-medium text-gray-600 truncate flex-1">{{ params.filename }}</span>
      <button
        class="w-5 h-5 flex items-center justify-center rounded text-gray-400 hover:text-gray-600 hover:bg-gray-100 bg-transparent border-none cursor-pointer"
        @click="emit('close')"
      >
        <div class="i-carbon-close text-xs"></div>
      </button>
    </div>

    <!-- Controls -->
    <div class="p-3 space-y-3">
      <!-- Align -->
      <div class="flex items-center justify-between">
        <span class="text-xs text-gray-600">Align</span>
        <div class="flex rounded-md border border-gray-200 overflow-hidden">
          <button v-for="a in ['left', 'center', 'right']" :key="a"
            class="px-2.5 py-1 text-[10px] border-none cursor-pointer transition-colors capitalize"
            :class="[
              align === a ? 'bg-indigo-50 text-indigo-600 font-medium' : 'bg-white text-gray-500 hover:bg-gray-50',
              a !== 'left' ? 'border-l border-gray-200' : '',
            ]"
            @click="align = a"
          >{{ a }}</button>
        </div>
      </div>

      <!-- Fit -->
      <div class="flex items-center justify-between">
        <span class="text-xs text-gray-600">Fit</span>
        <div class="flex rounded-md border border-gray-200 overflow-hidden">
          <button v-for="f in ['cover', 'contain', 'stretch']" :key="f"
            class="px-2 py-1 text-[10px] border-none cursor-pointer transition-colors capitalize"
            :class="[
              fit === f ? 'bg-indigo-50 text-indigo-600 font-medium' : 'bg-white text-gray-500 hover:bg-gray-50',
              f !== 'cover' ? 'border-l border-gray-200' : '',
            ]"
            @click="fit = f"
          >{{ f }}</button>
        </div>
      </div>

      <!-- Width -->
      <div>
        <div class="flex items-center justify-between mb-1">
          <span class="text-xs text-gray-600">Width</span>
          <span class="text-[10px] text-gray-400 font-mono bg-gray-50 px-1.5 py-0.5 rounded">{{ width }}%</span>
        </div>
        <input type="range" v-model.number="width" min="10" max="100" step="5" class="w-full accent-indigo-500" />
      </div>

      <!-- Height -->
      <div>
        <div class="flex items-center justify-between mb-1">
          <span class="text-xs text-gray-600">Height</span>
          <span class="text-[10px] text-gray-400 font-mono bg-gray-50 px-1.5 py-0.5 rounded">{{ heightDisplay }}</span>
        </div>
        <input type="range" v-model.number="height" min="0" max="800" step="10" class="w-full accent-indigo-500" />
        <div class="text-[9px] text-gray-300 mt-0.5">0 = auto</div>
      </div>

      <!-- Scaling -->
      <div class="flex items-center justify-between">
        <span class="text-xs text-gray-600">Scaling</span>
        <div class="flex rounded-md border border-gray-200 overflow-hidden">
          <button v-for="s in ['smooth', 'pixelated']" :key="s"
            class="px-2.5 py-1 text-[10px] border-none cursor-pointer transition-colors capitalize"
            :class="[
              scaling === s ? 'bg-indigo-50 text-indigo-600 font-medium' : 'bg-white text-gray-500 hover:bg-gray-50',
              s !== 'smooth' ? 'border-l border-gray-200' : '',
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
