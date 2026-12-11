<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import type { BaseCssVar } from '@/utils/css-vars'
import { varLabel, RANGE_META, parseRangeValue, formatRangeValue } from '@/utils/css-vars'
import EmptyState from '@/components/ui/EmptyState.vue'

const { t } = useI18n()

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
    emit('update', v.name, props.originals[v.name]!)
  }
}
</script>

<template>
  <EmptyState v-if="vars.length === 0" compact>{{ t('theme.varFieldList.noVars') }}</EmptyState>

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
            <label class="text-xs text-admin-fg" :title="varLabel(v.name)">
              {{ varLabel(v.name) }}
              <span class="text-[10px] text-admin-muted font-mono ml-1">--{{ v.name }}</span>
            </label>
            <button
              v-if="isChanged(v) && !readOnly"
              class="text-admin-muted hover:text-admin-accent bg-transparent border-none cursor-pointer p-0 ml-auto"
              :title="t('theme.varFieldList.resetToSaved')"
              @click="resetVar(v)"
            >
              <div class="i-carbon-undo block text-xs"></div>
            </button>
          </div>

          <!-- Color input -->
          <template v-if="v.kind === 'color'">
            <div class="flex items-center gap-2">
              <button
                type="button"
                class="w-8 h-8 rounded-md border border-admin-border p-0 shrink-0"
                :class="readOnly ? 'cursor-default' : 'cursor-pointer'"
                :style="{ backgroundColor: v.value }"
                :data-swatch="v.name"
                :disabled="readOnly"
                @click="emit('pick-color', v.name, $event)"
              ></button>
              <input
                type="text"
                :data-var="v.name"
                :value="v.value"
                :disabled="readOnly"
                @change="emit('update', v.name, ($event.target as HTMLInputElement).value)"
                class="w-24 px-2 py-1.5 text-xs rounded-md border border-admin-border font-mono bg-admin-surface outline-none focus:border-admin-accent disabled:bg-admin-bg disabled:text-admin-muted"
              >
            </div>
          </template>

          <!-- Image input -->
          <template v-else-if="v.kind === 'image'">
            <div class="flex items-center gap-2">
              <div
                v-if="v.value.startsWith('url(')"
                class="w-8 h-8 rounded-md border border-admin-border bg-admin-surface overflow-hidden shrink-0"
              >
                <img
                  :src="v.value.replace(/^url\(/, '').replace(/\)$/, '')"
                  class="w-full h-full object-cover"
                >
              </div>
              <div v-else class="w-8 h-8 rounded-md border border-admin-border bg-admin-surface flex items-center justify-center shrink-0">
                <div class="i-carbon-no-image text-sm text-admin-muted"></div>
              </div>
              <button
                v-if="!readOnly"
                class="px-2.5 py-1.5 text-xs rounded-md border border-admin-border text-admin-fg bg-admin-surface hover:bg-admin-accent-soft cursor-pointer transition-colors"
                @click="emit('pick-image', v.name)"
              >
                {{ t('theme.varFieldList.browse') }}
              </button>
              <button
                v-if="!readOnly && v.value !== 'none'"
                class="px-2.5 py-1.5 text-xs rounded-md border border-admin-border text-admin-muted bg-admin-surface hover:bg-admin-accent-soft cursor-pointer transition-colors"
                @click="emit('update', v.name, 'none')"
              >
                {{ t('theme.varFieldList.clear') }}
              </button>
            </div>
          </template>

          <!-- Range slider input -->
          <template v-else-if="v.kind === 'range'">
            <div class="flex items-center gap-2">
              <input
                type="range"
                :min="RANGE_META[v.name]!.min"
                :max="RANGE_META[v.name]!.max"
                :step="RANGE_META[v.name]!.step"
                :value="parseRangeValue(v.value, RANGE_META[v.name]!)"
                :disabled="readOnly"
                @input="emit('update', v.name, formatRangeValue(+($event.target as HTMLInputElement).value, RANGE_META[v.name]!))"
                class="w-28 h-1.5 accent-admin-accent"
              >
              <input
                type="text"
                :data-var="v.name"
                :value="v.value"
                :disabled="readOnly"
                @change="emit('update', v.name, ($event.target as HTMLInputElement).value)"
                class="w-16 px-1.5 py-1.5 text-xs rounded-md border border-admin-border font-mono bg-admin-surface outline-none focus:border-admin-accent disabled:bg-admin-bg disabled:text-admin-muted text-right"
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
              class="w-48 px-2 py-1.5 text-xs rounded-md border border-admin-border font-mono bg-admin-surface outline-none focus:border-admin-accent disabled:bg-admin-bg disabled:text-admin-muted"
            >
          </template>
        </div>
      </template>
    </template>
  </div>
</template>
