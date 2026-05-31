<script setup lang="ts">
// Presentational control panel for a manifest-driven (token + structure) theme.
// Props in, events out — no API calls. The owning workspace holds the data and
// performs persistence + live preview injection.
import { computed, ref } from 'vue'
import { ChromePicker } from 'vue-color'
import 'vue-color/style.css'
import RangeSlider from '@/components/ui/RangeSlider.vue'
import type {
  ThemeManifest,
  EditableToken,
  StructureVariant,
  ThemePreset,
} from '@/api/client'

const props = withDefaults(defineProps<{
  manifest: ThemeManifest
  tokenValues: Record<string, string>
  tokenOverrides: Record<string, string>
  structureValues: Record<string, string>
  structureOverrides: Record<string, string>
  readonly?: boolean
}>(), {
  readonly: false,
})

const emit = defineEmits<{
  'edit-token': [path: string, value: string]
  'edit-structure': [key: string, value: string]
  'apply-preset': [preset: ThemePreset]
}>()

const openPicker = ref<string | null>(null)

/** Token paths grouped by their first segment, for sectioned display. */
const GROUP_LABELS: Record<string, string> = {
  color: 'Palette',
  type: 'Type',
  dimension: 'Dimension',
  ornament: 'Ornament',
}

const groups = computed(() => {
  const g: Record<string, [string, EditableToken][]> = {}
  const editable = props.manifest.editable ?? {}
  for (const [path, tok] of Object.entries(editable)) {
    const seg = path.split('.')[0] || 'other'
    ;(g[seg] ??= []).push([path, tok])
  }
  return g
})

const structureEntries = computed<[string, StructureVariant][]>(() =>
  Object.entries(props.manifest.structure ?? {}),
)

const controlCount = computed(() => Object.keys(props.manifest.editable ?? {}).length)

const isTokenModified = (path: string) => path in props.tokenOverrides
const isStructureModified = (key: string) => key in props.structureOverrides

function onEditToken(path: string, val: string) {
  if (props.readonly) return
  emit('edit-token', path, val)
}

function onEditStructure(key: string, val: string) {
  if (props.readonly) return
  emit('edit-structure', key, val)
}

function onApplyPreset(p: ThemePreset) {
  if (props.readonly) return
  emit('apply-preset', p)
}

function togglePicker(path: string) {
  if (props.readonly) return
  openPicker.value = openPicker.value === path ? null : path
}

// ── range helpers (CSS dimension strings <-> numeric slider) ──
function numOf(s: string | null | undefined, dflt: number): number {
  const n = parseFloat(String(s ?? ''))
  return Number.isNaN(n) ? dflt : n
}
function unitOf(s: string | null | undefined): string {
  const m = String(s ?? '').match(/[a-z%]+$/i)
  return m ? m[0] : 'px'
}
function rangeNum(path: string, tok: EditableToken): number {
  return numOf(props.tokenValues[path], numOf(tok.min, 0))
}

/** A `select` token's resolved value may be a full font stack; match the
 * declared option it contains so the dropdown reflects the current value. */
function selectDisplay(path: string, tok: EditableToken): string {
  const cur = props.tokenValues[path] ?? ''
  const opts = tok.options ?? []
  return opts.find((o) => cur === o || cur.includes(o)) ?? ''
}

/** Structure toggle: checked when the resolved value is not the 'off' state. */
function structureChecked(key: string): boolean {
  return props.structureValues[key] !== 'off'
}

/** Structure select: reflect the resolved value if it is a declared option. */
function structureSelectDisplay(key: string, variant: StructureVariant): string {
  const cur = props.structureValues[key] ?? ''
  const opts = variant.options ?? []
  return opts.includes(cur) ? cur : (opts[0] ?? '')
}
</script>

<template>
  <div class="mc">
    <!-- Presets -->
    <section v-if="manifest.presets?.length" class="block">
      <div class="block-label">
        Palettes <span class="from-manifest">from manifest</span>
      </div>
      <div class="preset-grid">
        <button
          v-for="p in manifest.presets"
          :key="p.name"
          class="preset"
          :disabled="readonly"
          @click="onApplyPreset(p)"
        >
          <span class="preset-sw">
            <span
              v-for="(val, key) in p.tokens"
              :key="key"
              class="sw-cell"
              :style="{ background: val }"
            />
          </span>
          <span class="preset-name">{{ p.name }}</span>
        </button>
      </div>
    </section>

    <!-- Token controls, grouped by token family -->
    <section v-for="(entries, seg) in groups" :key="seg" class="block">
      <div class="block-label">{{ GROUP_LABELS[seg] || seg }}</div>

      <div v-for="[path, tok] in entries" :key="path" class="ctl">
        <div class="ctl-head">
          <span class="ctl-label">{{ tok.label || path }}</span>
          <span v-if="isTokenModified(path)" class="ctl-dot" title="Customized here" />
          <span class="ctl-path">{{ path }}</span>
        </div>

        <!-- color -->
        <div v-if="tok.control === 'color'" class="ctl-color">
          <button
            class="sw"
            :style="{ background: tokenValues[path] }"
            :disabled="readonly"
            @click="togglePicker(path)"
          />
          <input
            class="hex"
            :value="tokenValues[path]"
            :disabled="readonly"
            @input="onEditToken(path, ($event.target as HTMLInputElement).value)"
          >
          <div v-if="openPicker === path" class="picker-pop">
            <ChromePicker
              :model-value="tokenValues[path]"
              @update:model-value="(c: any) => onEditToken(path, typeof c === 'string' ? c : c.hex)"
            />
          </div>
        </div>

        <!-- select -->
        <select
          v-else-if="tok.control === 'select'"
          class="sel"
          :value="selectDisplay(path, tok)"
          :disabled="readonly"
          @change="onEditToken(path, ($event.target as HTMLSelectElement).value)"
        >
          <option v-for="o in (tok.options || [])" :key="o" :value="o">{{ o }}</option>
        </select>

        <!-- range -->
        <RangeSlider
          v-else-if="tok.control === 'range'"
          :model-value="rangeNum(path, tok)"
          :min="numOf(tok.min, 0)"
          :max="numOf(tok.max, 16)"
          :step="numOf(tok.step, 1)"
          :unit="unitOf(tok.max)"
          :disabled="readonly"
          @update:model-value="(v: number) => onEditToken(path, v + unitOf(tok.max))"
        />

        <!-- toggle -->
        <label v-else-if="tok.control === 'toggle'" class="tgl">
          <input
            type="checkbox"
            :checked="tokenValues[path] === 'true'"
            :disabled="readonly"
            @change="onEditToken(path, ($event.target as HTMLInputElement).checked ? 'true' : 'false')"
          >
          <span>{{ tok.label || path }}</span>
        </label>

        <!-- text -->
        <input
          v-else
          class="txt"
          :value="tokenValues[path]"
          :disabled="readonly"
          @input="onEditToken(path, ($event.target as HTMLInputElement).value)"
        >
      </div>
    </section>

    <!-- Structure variants (identity switches) -->
    <section v-if="structureEntries.length" class="block">
      <div class="block-label">Identity</div>

      <div v-for="[key, variant] in structureEntries" :key="key" class="ctl">
        <div class="ctl-head">
          <span class="ctl-label">{{ variant.label || key }}</span>
          <span v-if="isStructureModified(key)" class="ctl-dot" title="Customized here" />
          <span class="ctl-path">{{ key }}</span>
        </div>

        <!-- select variant -->
        <select
          v-if="variant.control === 'select'"
          class="sel"
          :value="structureSelectDisplay(key, variant)"
          :disabled="readonly"
          @change="onEditStructure(key, ($event.target as HTMLSelectElement).value)"
        >
          <option v-for="o in (variant.options || [])" :key="o" :value="o">{{ o }}</option>
        </select>

        <!-- toggle variant (on/off) -->
        <label v-else class="tgl">
          <input
            type="checkbox"
            :checked="structureChecked(key)"
            :disabled="readonly"
            @change="onEditStructure(key, ($event.target as HTMLInputElement).checked ? 'on' : 'off')"
          >
          <span>{{ variant.label || key }}</span>
        </label>
      </div>
    </section>

    <div v-if="!controlCount && !structureEntries.length" class="muted pad">
      This theme declares no editable tokens.
    </div>
    <div v-else class="foot muted">
      {{ controlCount }} control{{ controlCount === 1 ? '' : 's' }}
      <template v-if="manifest.presets?.length">
        · {{ manifest.presets.length }} preset{{ manifest.presets.length === 1 ? '' : 's' }}
      </template>
      <template v-if="structureEntries.length">
        · {{ structureEntries.length }} identity switch{{ structureEntries.length === 1 ? '' : 'es' }}
      </template>
      — declared by this theme's manifest.
    </div>
  </div>
</template>

<style scoped>
.mc { display: flex; flex-direction: column; }
.pad { padding: 1rem; }
.muted { color: #9ca3af; font-size: 0.72rem; }

.block { padding: 0.75rem 0.85rem; border-bottom: 1px solid #f3f4f6; }
.block-label { font-size: 0.6rem; text-transform: uppercase; letter-spacing: 0.06em; color: #9ca3af; font-weight: 700; margin-bottom: 0.5rem; display: flex; align-items: center; gap: 0.4rem; }
.from-manifest { font-size: 0.5rem; color: #a5b4fc; background: #eef2ff; padding: 0.05rem 0.35rem; border-radius: 8px; }

.preset-grid { display: grid; grid-template-columns: repeat(3, 1fr); gap: 0.4rem; }
.preset { border: 1px solid #e5e7eb; border-radius: 7px; padding: 0.4rem; cursor: pointer; background: #fff; text-align: left; transition: all 0.15s; }
.preset:hover { border-color: #6366f1; transform: translateY(-1px); }
.preset:disabled { opacity: 0.5; cursor: default; transform: none; }
.preset-sw { display: flex; gap: 2px; margin-bottom: 0.3rem; }
.sw-cell { flex: 1; height: 14px; border-radius: 3px; }
.preset-name { font-size: 0.6rem; font-weight: 600; color: #4b5563; }

.ctl { padding: 0.4rem 0; }
.ctl-head { display: flex; align-items: center; gap: 0.4rem; margin-bottom: 0.3rem; }
.ctl-label { font-size: 0.74rem; color: #374151; font-weight: 500; }
.ctl-dot { width: 6px; height: 6px; border-radius: 50%; background: #6366f1; }
.ctl-path { margin-left: auto; font-size: 0.58rem; color: #c2c7d0; font-family: ui-monospace, monospace; }

.ctl-color { display: flex; align-items: center; gap: 0.5rem; position: relative; }
.sw { width: 28px; height: 28px; border-radius: 6px; border: 1px solid #d1d5db; cursor: pointer; flex-shrink: 0; }
.sw:disabled { cursor: default; }
.hex { flex: 1; font-size: 0.72rem; font-family: ui-monospace, monospace; padding: 0.3rem 0.45rem; border: 1px solid #e5e7eb; border-radius: 5px; background: #fafafa; }
.picker-pop { position: absolute; top: 34px; left: 0; z-index: 50; box-shadow: 0 8px 30px rgba(0,0,0,0.18); border-radius: 8px; }

.sel, .txt { width: 100%; padding: 0.35rem 0.5rem; font-size: 0.74rem; border: 1px solid #d1d5db; border-radius: 6px; background: #fff; }
.txt { font-family: ui-monospace, monospace; }
.tgl { display: flex; align-items: center; gap: 0.4rem; font-size: 0.74rem; color: #4b5563; cursor: pointer; }

.foot { padding: 0.75rem 0.85rem; line-height: 1.5; }
</style>
