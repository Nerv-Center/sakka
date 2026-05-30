<script setup lang="ts">
import { ref, reactive, computed, onMounted, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { ChromePicker } from 'vue-color'
import 'vue-color/style.css'
import RangeSlider from '../components/ui/RangeSlider.vue'
import {
  getThemeManifest,
  getThemeTokens,
  putThemeTokens,
  type ThemeManifest,
  type EditableToken,
  type ThemePreset,
  type ThemeScope,
} from '../api/client'

const route = useRoute()
const router = useRouter()
const themeSlug = computed(() => String(route.params.slug || ''))

const manifest = ref<ThemeManifest | null>(null)
/** Effective current value per token path (theme + inheritance + this scope). */
const values = reactive<Record<string, string>>({})
/** This scope's own override set — the dirty payload we PUT. */
const overrides = reactive<Record<string, string>>({})
const scope = ref<ThemeScope>('default')

const loading = ref(true)
const saving = ref(false)
const error = ref('')
const dirty = ref(false)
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
  const editable = manifest.value?.editable ?? {}
  for (const [path, tok] of Object.entries(editable)) {
    const seg = path.split('.')[0] || 'other'
    ;(g[seg] ??= []).push([path, tok])
  }
  return g
})
const controlCount = computed(() => Object.keys(manifest.value?.editable ?? {}).length)

// ── Representative preview: map token paths to the preview's own custom
// properties, so it recolours live regardless of whether the theme's skin is
// tokenized yet. This map is the preview's concern only — saved overrides are
// keyed by token path and the engine resolves the real CSS vars.
const previewStyle = computed<Record<string, string>>(() => {
  const v = values
  return {
    '--pv-bg': v['color.paper'] ?? '#fafafa',
    '--pv-fg': v['color.ink'] ?? '#1a1a1a',
    '--pv-accent': v['color.accent'] ?? '#2563eb',
    '--pv-muted': v['color.muted'] ?? '#6b7280',
    '--pv-panel': v['color.panel'] ?? '#ffffff',
    '--pv-radius': v['dimension.radius'] ?? '8px',
    '--pv-font': v['type.font-body'] ?? 'system-ui, sans-serif',
  }
})
const glyph = computed(() => values['ornament.glyph'] ?? '')

async function load() {
  if (!themeSlug.value) return
  loading.value = true
  error.value = ''
  try {
    const [m, t] = await Promise.all([
      getThemeManifest(themeSlug.value),
      getThemeTokens(themeSlug.value, scope.value),
    ])
    manifest.value = m
    clear(values)
    Object.assign(values, t.values)
    clear(overrides)
    Object.assign(overrides, t.overrides)
    dirty.value = false
  } catch (e: unknown) {
    error.value = e instanceof Error ? e.message : 'Failed to load theme'
  } finally {
    loading.value = false
  }
}

function clear(o: Record<string, string>) {
  for (const k of Object.keys(o)) delete o[k]
}

function onEdit(path: string, val: string) {
  values[path] = val
  overrides[path] = val
  dirty.value = true
}

function applyPreset(p: ThemePreset) {
  for (const [path, val] of Object.entries(p.tokens)) {
    values[path] = val
    overrides[path] = val
  }
  dirty.value = true
}

const isModified = (path: string) => path in overrides

async function save() {
  saving.value = true
  error.value = ''
  try {
    await putThemeTokens(themeSlug.value, { ...overrides }, scope.value)
    dirty.value = false
  } catch (e: unknown) {
    error.value = e instanceof Error ? e.message : 'Failed to save'
  } finally {
    saving.value = false
  }
}

async function clearAll() {
  saving.value = true
  error.value = ''
  try {
    await putThemeTokens(themeSlug.value, {}, scope.value)
    await load()
  } catch (e: unknown) {
    error.value = e instanceof Error ? e.message : 'Failed to clear'
  } finally {
    saving.value = false
  }
}

// ── range helpers (CSS dimension strings ↔ numeric slider) ──
function numOf(s: string | null | undefined, dflt: number): number {
  const n = parseFloat(String(s ?? ''))
  return Number.isNaN(n) ? dflt : n
}
function unitOf(s: string | null | undefined): string {
  const m = String(s ?? '').match(/[a-z%]+$/i)
  return m ? m[0] : 'px'
}
function rangeNum(path: string, tok: EditableToken): number {
  return numOf(values[path], numOf(tok.min, 0))
}
/** A `select` token's resolved value may be a full font stack; match the
 * declared option it contains so the dropdown reflects the current value. */
function selectDisplay(path: string, tok: EditableToken): string {
  const cur = values[path] ?? ''
  const opts = tok.options ?? []
  return opts.find((o) => cur === o || cur.includes(o)) ?? ''
}

onMounted(load)
watch(themeSlug, load)
</script>

<template>
  <div class="mte">
    <!-- Toolbar -->
    <header class="mte-toolbar">
      <button class="back" @click="router.push('/admin/themes')">&larr; Themes</button>
      <span class="title">
        {{ manifest?.name || themeSlug }}
        <span class="tag">customize</span>
      </span>
      <span class="scope-label" title="Per-space scopes are coming next">
        scope: theme-wide default
      </span>
      <span class="spacer" />
      <span v-if="error" class="err">{{ error }}</span>
      <span v-else-if="dirty" class="status">Unsaved changes</span>
      <button class="ghost" :disabled="saving" @click="clearAll">Reset</button>
      <button class="primary" :disabled="!dirty || saving" @click="save">
        {{ saving ? 'Saving…' : 'Save' }}
      </button>
    </header>

    <div class="mte-main">
      <!-- Sidebar -->
      <aside class="mte-sidebar">
        <div v-if="loading" class="muted pad">Loading manifest…</div>

        <template v-else>
          <!-- Presets -->
          <section v-if="manifest?.presets?.length" class="block">
            <div class="block-label">
              Palettes <span class="from-manifest">from manifest</span>
            </div>
            <div class="preset-grid">
              <button
                v-for="p in manifest.presets"
                :key="p.name"
                class="preset"
                @click="applyPreset(p)"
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

          <!-- Controls, grouped by token family -->
          <section v-for="(entries, seg) in groups" :key="seg" class="block">
            <div class="block-label">{{ GROUP_LABELS[seg] || seg }}</div>

            <div v-for="[path, tok] in entries" :key="path" class="ctl">
              <div class="ctl-head">
                <span class="ctl-label">{{ tok.label || path }}</span>
                <span v-if="isModified(path)" class="ctl-dot" title="Customized here" />
                <span class="ctl-path">{{ path }}</span>
              </div>

              <!-- color -->
              <div v-if="tok.control === 'color'" class="ctl-color">
                <button
                  class="sw"
                  :style="{ background: values[path] }"
                  @click="openPicker = openPicker === path ? null : path"
                />
                <input
                  class="hex"
                  :value="values[path]"
                  @input="onEdit(path, ($event.target as HTMLInputElement).value)"
                >
                <div v-if="openPicker === path" class="picker-pop">
                  <ChromePicker
                    :model-value="values[path]"
                    @update:model-value="(c: any) => onEdit(path, typeof c === 'string' ? c : c.hex)"
                  />
                </div>
              </div>

              <!-- select -->
              <select
                v-else-if="tok.control === 'select'"
                class="sel"
                :value="selectDisplay(path, tok)"
                @change="onEdit(path, ($event.target as HTMLSelectElement).value)"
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
                @update:model-value="(v: number) => onEdit(path, v + unitOf(tok.max))"
              />

              <!-- toggle -->
              <label v-else-if="tok.control === 'toggle'" class="tgl">
                <input
                  type="checkbox"
                  :checked="values[path] === 'true'"
                  @change="onEdit(path, ($event.target as HTMLInputElement).checked ? 'true' : 'false')"
                >
                <span>{{ tok.label || path }}</span>
              </label>

              <!-- text -->
              <input
                v-else
                class="txt"
                :value="values[path]"
                @input="onEdit(path, ($event.target as HTMLInputElement).value)"
              >
            </div>
          </section>

          <div v-if="!controlCount" class="muted pad">
            This theme declares no editable tokens.
          </div>
          <div v-else class="foot muted">
            {{ controlCount }} control{{ controlCount === 1 ? '' : 's' }}
            <template v-if="manifest?.presets?.length">
              · {{ manifest.presets.length }} preset{{ manifest.presets.length === 1 ? '' : 's' }}
            </template>
            — declared by this theme's manifest.
          </div>
        </template>
      </aside>

      <!-- Representative live preview -->
      <main class="mte-preview">
        <div class="pv" :style="previewStyle">
          <div class="pv-chrome">
            <span class="pv-dots"><i /><i /><i /></span>
            <span class="pv-crumb">{{ manifest?.name || themeSlug }}</span>
          </div>
          <div class="pv-body">
            <div class="pv-kicker">live preview</div>
            <h2 class="pv-title"><span v-if="glyph" class="pv-glyph">{{ glyph }}</span>Sample Heading</h2>
            <p class="pv-p">
              Body copy renders in the chosen palette and font. Edit a token on the
              left, or pick a palette — this preview recolours live.
            </p>
            <div class="pv-panel">
              <strong>A panel / card</strong>
              <p>Inset surface using the panel colour and the corner radius.</p>
            </div>
            <div class="pv-row">
              <button class="pv-btn">Accent action</button>
              <span class="pv-tags"><span>tag</span><span>tag</span></span>
            </div>
          </div>
        </div>
      </main>
    </div>
  </div>
</template>

<style scoped>
.mte { display: flex; flex-direction: column; height: 100%; min-height: 0; background: var(--admin-bg, #f4f5f7); }

.mte-toolbar {
  display: flex; align-items: center; gap: 0.6rem; height: 48px; padding: 0 0.9rem;
  background: #fff; border-bottom: 1px solid #e5e7eb; flex-shrink: 0;
}
.back { border: none; background: none; color: #6b7280; font-size: 0.8rem; cursor: pointer; }
.title { font-weight: 600; font-size: 0.9rem; display: flex; align-items: center; gap: 0.4rem; }
.tag { font-size: 0.58rem; font-weight: 600; color: #4338ca; background: #eef2ff; padding: 0.1rem 0.4rem; border-radius: 10px; }
.scope-label { font-size: 0.68rem; color: #9ca3af; margin-left: 0.5rem; }
.spacer { flex: 1; }
.status { font-size: 0.72rem; color: #f59e0b; }
.err { font-size: 0.72rem; color: #dc2626; }
.primary { padding: 0.35rem 1rem; font-size: 0.78rem; font-weight: 600; border: none; border-radius: 6px; background: #6366f1; color: #fff; cursor: pointer; }
.primary:disabled { opacity: 0.5; cursor: default; }
.ghost { padding: 0.35rem 0.75rem; font-size: 0.78rem; border: 1px solid #e5e7eb; border-radius: 6px; background: #fff; color: #6b7280; cursor: pointer; }

.mte-main { flex: 1; display: flex; min-height: 0; }
.mte-sidebar { width: 320px; min-width: 320px; background: #fff; border-right: 1px solid #e5e7eb; overflow-y: auto; }
.pad { padding: 1rem; }
.muted { color: #9ca3af; font-size: 0.72rem; }

.block { padding: 0.75rem 0.85rem; border-bottom: 1px solid #f3f4f6; }
.block-label { font-size: 0.6rem; text-transform: uppercase; letter-spacing: 0.06em; color: #9ca3af; font-weight: 700; margin-bottom: 0.5rem; display: flex; align-items: center; gap: 0.4rem; }
.from-manifest { font-size: 0.5rem; color: #a5b4fc; background: #eef2ff; padding: 0.05rem 0.35rem; border-radius: 8px; }

.preset-grid { display: grid; grid-template-columns: repeat(3, 1fr); gap: 0.4rem; }
.preset { border: 1px solid #e5e7eb; border-radius: 7px; padding: 0.4rem; cursor: pointer; background: #fff; text-align: left; transition: all 0.15s; }
.preset:hover { border-color: #6366f1; transform: translateY(-1px); }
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
.hex { flex: 1; font-size: 0.72rem; font-family: ui-monospace, monospace; padding: 0.3rem 0.45rem; border: 1px solid #e5e7eb; border-radius: 5px; background: #fafafa; }
.picker-pop { position: absolute; top: 34px; left: 0; z-index: 50; box-shadow: 0 8px 30px rgba(0,0,0,0.18); border-radius: 8px; }

.sel, .txt { width: 100%; padding: 0.35rem 0.5rem; font-size: 0.74rem; border: 1px solid #d1d5db; border-radius: 6px; background: #fff; }
.txt { font-family: ui-monospace, monospace; }
.tgl { display: flex; align-items: center; gap: 0.4rem; font-size: 0.74rem; color: #4b5563; cursor: pointer; }

.foot { padding: 0.75rem 0.85rem; line-height: 1.5; }

/* Preview */
.mte-preview { flex: 1; display: flex; align-items: flex-start; justify-content: center; padding: 1.6rem; overflow: auto; }
.pv {
  width: 100%; max-width: 560px; background: var(--pv-bg); color: var(--pv-fg);
  font-family: var(--pv-font); border-radius: var(--pv-radius); overflow: hidden;
  box-shadow: 0 8px 30px rgba(0,0,0,0.12); border: 1px solid rgba(128,128,128,0.18);
  transition: background 0.3s, color 0.3s, border-radius 0.2s;
}
.pv-chrome { display: flex; align-items: center; gap: 0.5rem; padding: 0.5rem 0.8rem; border-bottom: 1px solid rgba(128,128,128,0.18); }
.pv-dots { display: flex; gap: 5px; }
.pv-dots i { width: 9px; height: 9px; border-radius: 50%; background: var(--pv-accent); opacity: 0.7; }
.pv-crumb { font-size: 0.65rem; color: var(--pv-muted); font-family: ui-monospace, monospace; }
.pv-body { padding: 1.2rem 1.3rem 1.5rem; }
.pv-kicker { font-size: 0.62rem; letter-spacing: 0.08em; text-transform: uppercase; color: var(--pv-accent); margin-bottom: 0.5rem; }
.pv-title { font-size: 1.4rem; font-weight: 700; margin: 0 0 0.5rem; display: flex; align-items: baseline; gap: 0.4rem; }
.pv-glyph { color: var(--pv-accent); }
.pv-p { font-size: 0.85rem; line-height: 1.65; color: var(--pv-fg); opacity: 0.9; margin: 0 0 1rem; }
.pv-panel { background: var(--pv-panel); border: 1px solid rgba(128,128,128,0.15); border-radius: var(--pv-radius); padding: 0.7rem 0.85rem; margin-bottom: 1rem; }
.pv-panel strong { font-size: 0.8rem; }
.pv-panel p { font-size: 0.72rem; opacity: 0.7; margin: 0.2rem 0 0; }
.pv-row { display: flex; align-items: center; gap: 0.75rem; }
.pv-btn { background: var(--pv-accent); color: #fff; border: none; border-radius: var(--pv-radius); padding: 0.4rem 0.9rem; font-size: 0.78rem; font-weight: 600; cursor: pointer; }
.pv-tags { display: flex; gap: 0.4rem; }
.pv-tags span { font-size: 0.62rem; color: var(--pv-accent); border: 1px solid var(--pv-accent); border-radius: var(--pv-radius); padding: 0.1rem 0.45rem; }
</style>
