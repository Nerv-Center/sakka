<script setup lang="ts">
import { ref, watch, computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { MediaParams } from '@/editor/mediaParams'
import RangeSlider from '@/components/ui/RangeSlider.vue'

const { t } = useI18n()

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
  <div class="border-t border-admin-border bg-admin-surface shrink-0">
    <!-- Header: filename + close -->
    <div class="flex items-center gap-2 px-3 py-1.5 bg-admin-bg border-b border-admin-border">
      <div class="i-carbon-image text-xs text-admin-muted shrink-0"></div>
      <span class="text-[11px] text-admin-muted truncate flex-1 font-medium">{{ params.filename.split('/').pop() }}</span>
      <button
        class="w-5 h-5 flex items-center justify-center rounded text-admin-muted hover:text-admin-fg hover:bg-admin-accent-soft bg-transparent border-none cursor-pointer transition-colors shrink-0"
        :title="t('editor.imageEditPanel.close')"
        @click="emit('close')"
      >
        <div class="i-carbon-close text-xs"></div>
      </button>
    </div>

    <!-- Controls grid -->
    <div class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-2 px-3 py-2.5 items-center" style="grid-template-columns: auto 1fr">
      <!-- Align -->
      <span class="text-[11px] text-admin-muted">{{ t('editor.imageEditPanel.align') }}</span>
      <div class="flex rounded border border-admin-border overflow-hidden w-fit">
        <button
          class="seg-btn"
          :class="align === 'left' ? 'seg-active' : 'seg-idle'"
          :title="t('editor.imageEditPanel.alignLeft')"
          @click="align = 'left'"
        ><div class="i-sakka-img-align-left text-base"></div></button>
        <button
          class="seg-btn"
          :class="align === 'center' ? 'seg-active' : 'seg-idle'"
          :title="t('editor.imageEditPanel.alignCenter')"
          @click="align = 'center'"
        ><div class="i-sakka-img-align-center text-base"></div></button>
        <button
          class="seg-btn"
          :class="align === 'right' ? 'seg-active' : 'seg-idle'"
          :title="t('editor.imageEditPanel.alignRight')"
          @click="align = 'right'"
        ><div class="i-sakka-img-align-right text-base"></div></button>
      </div>

      <!-- Fit -->
      <span class="text-[11px] text-admin-muted">{{ t('editor.imageEditPanel.fit') }}</span>
      <div class="flex rounded border border-admin-border overflow-hidden w-fit">
        <button
          class="seg-btn"
          :class="fit === 'cover' ? 'seg-active' : 'seg-idle'"
          :title="t('editor.imageEditPanel.fitCover')"
          @click="fit = 'cover'"
        ><div class="i-carbon-crop text-sm"></div> <span class="seg-label">{{ t('editor.imageEditPanel.cover') }}</span></button>
        <button
          class="seg-btn"
          :class="fit === 'contain' ? 'seg-active' : 'seg-idle'"
          :title="t('editor.imageEditPanel.fitContain')"
          @click="fit = 'contain'"
        ><div class="i-carbon-center-to-fit text-sm"></div> <span class="seg-label">{{ t('editor.imageEditPanel.contain') }}</span></button>
        <button
          class="seg-btn"
          :class="fit === 'stretch' ? 'seg-active' : 'seg-idle'"
          :title="t('editor.imageEditPanel.fitStretch')"
          @click="fit = 'stretch'"
        ><div class="i-carbon-fit-to-width text-sm"></div> <span class="seg-label">{{ t('editor.imageEditPanel.stretch') }}</span></button>
      </div>

      <!-- Scale -->
      <span class="text-[11px] text-admin-muted">{{ t('editor.imageEditPanel.scale') }}</span>
      <div class="flex rounded border border-admin-border overflow-hidden w-fit">
        <button
          class="seg-btn"
          :class="scaling === 'smooth' ? 'seg-active' : 'seg-idle'"
          :title="t('editor.imageEditPanel.smoothScaling')"
          @click="scaling = 'smooth'"
        ><div class="i-carbon-smoothing text-sm"></div> <span class="seg-label">{{ t('editor.imageEditPanel.smooth') }}</span></button>
        <button
          class="seg-btn"
          :class="scaling === 'pixelated' ? 'seg-active' : 'seg-idle'"
          :title="t('editor.imageEditPanel.pixelatedScaling')"
          @click="scaling = 'pixelated'"
        ><div class="i-carbon-grid text-sm"></div> <span class="seg-label">{{ t('editor.imageEditPanel.pixel') }}</span></button>
      </div>

      <!-- Width -->
      <RangeSlider
        :model-value="width"
        :min="10" :max="100" :step="5"
        label="Width" unit="%"
        :default-value="100"
        :snaps="[25, 50, 75, 100]"
        compact
        @update:model-value="width = $event"
      />

      <!-- Height -->
      <RangeSlider
        :model-value="height"
        :min="0" :max="800" :step="10"
        label="Height" unit="pt"
        :default-value="0"
        compact
        @update:model-value="height = $event"
      />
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
  background: var(--admin-accent-soft);
  color: var(--admin-accent);
  font-weight: 500;
}
.seg-idle {
  background: var(--admin-surface);
  color: var(--admin-muted);
}
.seg-idle:hover {
  background: var(--admin-accent-soft);
  color: var(--admin-fg);
}
.seg-label {
  font-size: 10px;
}
</style>
