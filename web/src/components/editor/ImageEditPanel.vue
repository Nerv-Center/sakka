<script setup lang="ts">
import { ref, watch, computed } from 'vue'
import type { MediaParams } from '@/editor/mediaParams'

const props = defineProps<{
  params: MediaParams
}>()

const emit = defineEmits<{
  update: [params: MediaParams]
  close: []
}>()

const fit = ref(props.params.fit || 'cover')
const width = ref(parseInt(props.params.width ?? '100', 10))
const height = ref(props.params.height === 'auto' || !props.params.height ? 0 : parseInt(props.params.height, 10))
const scaling = ref(props.params.scaling || 'smooth')
const align = ref(props.params.align || 'left')

const heightDisplay = computed(() => height.value === 0 ? 'auto' : height.value + 'pt')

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

watch(() => props.params.filename, () => {
  fit.value = props.params.fit || 'cover'
  width.value = parseInt(props.params.width ?? '100', 10)
  height.value = props.params.height === 'auto' || !props.params.height ? 0 : parseInt(props.params.height, 10)
  scaling.value = props.params.scaling || 'smooth'
  align.value = props.params.align || 'left'
})
</script>

<template>
  <div class="border-t border-gray-200 bg-white shrink-0">
    <!-- Header: filename + close -->
    <div class="flex items-center gap-2 px-3 py-1.5 bg-gray-50/80 border-b border-gray-100">
      <div class="i-carbon-image text-xs text-gray-400 shrink-0"></div>
      <span class="text-[11px] text-gray-500 truncate flex-1 font-medium">{{ params.filename.split('/').pop() }}</span>
      <button
        class="w-5 h-5 flex items-center justify-center rounded text-gray-300 hover:text-gray-500 hover:bg-gray-100 bg-transparent border-none cursor-pointer transition-colors shrink-0"
        title="Close"
        @click="emit('close')"
      >
        <div class="i-carbon-close text-xs"></div>
      </button>
    </div>

    <!-- Controls grid -->
    <div class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-2 px-3 py-2.5 items-center" style="grid-template-columns: auto 1fr">
      <!-- Align -->
      <span class="text-[11px] text-gray-500">Align</span>
      <div class="flex rounded border border-gray-200 overflow-hidden w-fit">
        <button
          class="seg-btn"
          :class="align === 'left' ? 'seg-active' : 'seg-idle'"
          title="Image left, text wraps right"
          @click="align = 'left'"
        ><div class="i-sakka-img-align-left text-base"></div></button>
        <button
          class="seg-btn"
          :class="align === 'center' ? 'seg-active' : 'seg-idle'"
          title="Image centered between text"
          @click="align = 'center'"
        ><div class="i-sakka-img-align-center text-base"></div></button>
        <button
          class="seg-btn"
          :class="align === 'right' ? 'seg-active' : 'seg-idle'"
          title="Image right, text wraps left"
          @click="align = 'right'"
        ><div class="i-sakka-img-align-right text-base"></div></button>
      </div>

      <!-- Fit -->
      <span class="text-[11px] text-gray-500">Fit</span>
      <div class="flex rounded border border-gray-200 overflow-hidden w-fit">
        <button
          class="seg-btn"
          :class="fit === 'cover' ? 'seg-active' : 'seg-idle'"
          title="Cover — fill and crop"
          @click="fit = 'cover'"
        ><div class="i-carbon-crop text-sm"></div> <span class="seg-label">Cover</span></button>
        <button
          class="seg-btn"
          :class="fit === 'contain' ? 'seg-active' : 'seg-idle'"
          title="Contain — fit inside"
          @click="fit = 'contain'"
        ><div class="i-carbon-center-to-fit text-sm"></div> <span class="seg-label">Contain</span></button>
        <button
          class="seg-btn"
          :class="fit === 'stretch' ? 'seg-active' : 'seg-idle'"
          title="Stretch — distort to fill"
          @click="fit = 'stretch'"
        ><div class="i-carbon-fit-to-width text-sm"></div> <span class="seg-label">Stretch</span></button>
      </div>

      <!-- Scale -->
      <span class="text-[11px] text-gray-500">Scale</span>
      <div class="flex rounded border border-gray-200 overflow-hidden w-fit">
        <button
          class="seg-btn"
          :class="scaling === 'smooth' ? 'seg-active' : 'seg-idle'"
          title="Smooth scaling"
          @click="scaling = 'smooth'"
        ><div class="i-carbon-smoothing text-sm"></div> <span class="seg-label">Smooth</span></button>
        <button
          class="seg-btn"
          :class="scaling === 'pixelated' ? 'seg-active' : 'seg-idle'"
          title="Pixelated — crisp pixels"
          @click="scaling = 'pixelated'"
        ><div class="i-carbon-grid text-sm"></div> <span class="seg-label">Pixel</span></button>
      </div>

      <!-- Width -->
      <div class="flex items-center gap-1.5">
        <div class="i-carbon-arrow-right text-xs text-gray-400"></div>
        <span class="text-[11px] text-gray-500">Width</span>
      </div>
      <div class="flex items-center gap-2">
        <input type="range" v-model.number="width" min="10" max="100" step="5" class="flex-1 accent-indigo-500" />
        <span class="text-[10px] text-gray-400 font-mono w-8 text-right shrink-0">{{ width }}%</span>
      </div>

      <!-- Height -->
      <div class="flex items-center gap-1.5">
        <div class="i-carbon-arrow-down text-xs text-gray-400"></div>
        <span class="text-[11px] text-gray-500">Height</span>
      </div>
      <div class="flex items-center gap-2">
        <input type="range" v-model.number="height" min="0" max="800" step="10" class="flex-1 accent-indigo-500" />
        <span class="text-[10px] text-gray-400 font-mono w-10 text-right shrink-0">{{ heightDisplay }}</span>
      </div>
    </div>

    <!-- Source preview -->
    <div class="px-3 py-1.5 bg-[#1e1e2e] text-[10px] font-mono text-[#cdd6f4] overflow-x-auto whitespace-nowrap">
      <span class="text-[#89b4fa]">#media</span>(<span class="text-[#a6e3a1]">"{{ params.filename }}"</span><template v-if="align !== 'left'">, <span class="text-[#fab387]">align:</span> <span class="text-[#cba6f7]">{{ align }}</span></template><template v-if="width !== 100">, <span class="text-[#fab387]">width:</span> {{ width }}%</template><template v-if="height > 0">, <span class="text-[#fab387]">height:</span> {{ height }}pt</template><template v-if="fit !== 'cover'">, <span class="text-[#fab387]">fit:</span> <span class="text-[#a6e3a1]">"{{ fit }}"</span></template><template v-if="scaling === 'pixelated'">, <span class="text-[#fab387]">scaling:</span> <span class="text-[#a6e3a1]">"pixelated"</span></template>)
    </div>
  </div>
</template>

<style scoped>
.seg-btn {
  display: flex;
  align-items: center;
  gap: 3px;
  padding: 4px 8px;
  border: none;
  cursor: pointer;
  font-size: 10px;
  transition: all 0.1s;
}
.seg-active {
  background: #eef2ff;
  color: #4f46e5;
  font-weight: 500;
}
.seg-idle {
  background: #fff;
  color: #9ca3af;
}
.seg-idle:hover {
  background: #f9fafb;
  color: #6b7280;
}
.seg-label {
  font-size: 10px;
}
</style>
