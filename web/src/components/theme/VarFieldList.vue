<script setup lang="ts">
import type { BaseCssVar } from '@/utils/css-vars'
import { varLabel, RANGE_META, parseRangeValue, formatRangeValue } from '@/utils/css-vars'

const props = defineProps<{
  vars: BaseCssVar[]
  readOnly: boolean
  hasDecoImage: boolean
  /** Original values keyed by var name — enables per-field reset */
  originals?: Record<string, string>
}>()

const emit = defineEmits<{
  update: [name: string, value: string]
  'pick-color': [name: string, event: MouseEvent]
  'pick-image': [name: string]
}>()

function isChanged(v: BaseCssVar): boolean {
  if (!props.originals) return false
  return v.name in props.originals && props.originals[v.name] !== v.value
}

function resetVar(v: BaseCssVar) {
  if (props.originals && v.name in props.originals) {
    emit('update', v.name, props.originals[v.name])
  }
}
</script>

<template>
  <div v-if="vars.length === 0" class="text-sm text-gray-400">
    No variables in this group.
  </div>

  <div v-else class="flex flex-wrap gap-x-6 gap-y-3">
    <template
      v-for="v in vars"
      :key="v.name"
    >
      <!-- Skip deco sliders when no image is set -->
      <template v-if="v.name.startsWith('deco-') && v.name !== 'deco-image' && !hasDecoImage">
        <!-- hidden -->
      </template>
      <template v-else>
        <div class="min-w-48">
          <div class="flex items-center gap-1 mb-1">
            <label class="text-xs text-gray-600" :title="varLabel(v.name)">
              {{ varLabel(v.name) }}
              <span class="text-[10px] text-gray-300 font-mono ml-1">--{{ v.name }}</span>
            </label>
            <button
              v-if="isChanged(v) && !readOnly"
              class="text-gray-300 hover:text-admin-accent bg-transparent border-none cursor-pointer p-0 ml-auto"
              title="Reset to saved value"
              @mousedown.stop
              @click="resetVar(v)"
            >
              <div class="i-carbon-undo text-xs"></div>
            </button>
          </div>

          <!-- Color input -->
          <template v-if="v.kind === 'color'">
            <div class="flex items-center gap-2">
              <button
                class="w-8 h-8 rounded-md border border-gray-300 p-0 shrink-0"
                :class="readOnly ? 'cursor-default' : 'cursor-pointer'"
                :style="{ backgroundColor: v.value }"
                :data-swatch="v.name"
                @click="emit('pick-color', v.name, $event)"
              ></button>
              <input
                type="text"
                :data-var="v.name"
                :value="v.value"
                :disabled="readOnly"
                @change="emit('update', v.name, ($event.target as HTMLInputElement).value)"
                class="w-24 px-2 py-1.5 text-xs rounded-md border border-gray-300 font-mono bg-white outline-none focus:border-admin-accent disabled:bg-gray-50 disabled:text-gray-400"
              >
            </div>
          </template>

          <!-- Image input -->
          <template v-else-if="v.kind === 'image'">
            <div class="flex items-center gap-2">
              <div
                v-if="v.value.startsWith('url(')"
                class="w-8 h-8 rounded-md border border-gray-300 bg-gray-50 overflow-hidden shrink-0"
              >
                <img
                  :src="v.value.replace(/^url\(/, '').replace(/\)$/, '')"
                  class="w-full h-full object-cover"
                >
              </div>
              <div v-else class="w-8 h-8 rounded-md border border-gray-300 bg-gray-50 flex items-center justify-center shrink-0">
                <div class="i-carbon-no-image text-sm text-gray-300"></div>
              </div>
              <button
                v-if="!readOnly"
                class="px-2.5 py-1.5 text-xs rounded-md border border-gray-300 text-gray-600 bg-white hover:bg-gray-50 cursor-pointer transition-colors"
                @click="emit('pick-image', v.name)"
              >
                Browse
              </button>
              <button
                v-if="!readOnly && v.value !== 'none'"
                class="px-2.5 py-1.5 text-xs rounded-md border border-gray-300 text-gray-400 bg-white hover:bg-gray-50 cursor-pointer transition-colors"
                @click="emit('update', v.name, 'none')"
              >
                Clear
              </button>
            </div>
          </template>

          <!-- Range slider input -->
          <template v-else-if="v.kind === 'range'">
            <div class="flex items-center gap-2">
              <input
                type="range"
                :min="RANGE_META[v.name].min"
                :max="RANGE_META[v.name].max"
                :step="RANGE_META[v.name].step"
                :value="parseRangeValue(v.value, RANGE_META[v.name])"
                :disabled="readOnly"
                @input="emit('update', v.name, formatRangeValue(+($event.target as HTMLInputElement).value, RANGE_META[v.name]))"
                class="w-28 h-1.5 accent-admin-accent"
              >
              <input
                type="text"
                :data-var="v.name"
                :value="v.value"
                :disabled="readOnly"
                @change="emit('update', v.name, ($event.target as HTMLInputElement).value)"
                class="w-16 px-1.5 py-1.5 text-xs rounded-md border border-gray-300 font-mono bg-white outline-none focus:border-admin-accent disabled:bg-gray-50 disabled:text-gray-400 text-right"
              >
            </div>
          </template>

          <!-- Size / text input -->
          <template v-else>
            <input
              type="text"
              :data-var="v.name"
              :value="v.value"
              :disabled="readOnly"
              @change="emit('update', v.name, ($event.target as HTMLInputElement).value)"
              class="w-48 px-2 py-1.5 text-xs rounded-md border border-gray-300 font-mono bg-white outline-none focus:border-admin-accent disabled:bg-gray-50 disabled:text-gray-400"
            >
          </template>
        </div>
      </template>
    </template>
  </div>
</template>
