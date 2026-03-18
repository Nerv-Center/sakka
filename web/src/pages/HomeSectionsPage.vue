<script setup lang="ts">
import { ref, computed } from 'vue'
import { getHomeSections, updateHomeSections, previewHomeSections } from '@/api/client'
import { usePageLoad } from '@/composables/usePageLoad'
import { useSaveState } from '@/composables/useSaveState'

const { saving, saveStatus, error, save: doSave } = useSaveState()

type Section = Record<string, unknown>
type SectionTypeDef = { name: string; label: string; fields: { name: string; label: string; field_type: string; default?: unknown }[] }

const sections = ref<Section[]>([])
const original = ref('')
const sectionTypes = ref<SectionTypeDef[]>([])

const isDirty = computed(() => JSON.stringify(sections.value) !== original.value)

const { loading } = usePageLoad(async () => {
  const data = await getHomeSections()
  sections.value = data.sections
  sectionTypes.value = data.types
  original.value = JSON.stringify(data.sections)
  // Render initial preview after data loads
  setTimeout(() => renderPreview(), 100)
}, error)

function typeLabel(name: string) {
  return sectionTypes.value.find(t => t.name === name)?.label || name
}

function fieldsFor(type: string) {
  return sectionTypes.value.find(t => t.name === type)?.fields || []
}

function addSection(type: string) {
  const def = sectionTypes.value.find(t => t.name === type)
  const sec: Section = { type }
  if (def) {
    for (const f of def.fields) {
      if (f.default !== undefined) sec[f.name] = JSON.parse(JSON.stringify(f.default))
    }
  }
  sections.value.push(sec)
}

function removeSection(index: number) {
  sections.value.splice(index, 1)
}

function moveUp(index: number) {
  if (index <= 0) return
  const arr = sections.value
  ;[arr[index - 1], arr[index]] = [arr[index], arr[index - 1]]
}

function moveDown(index: number) {
  if (index >= sections.value.length - 1) return
  const arr = sections.value
  ;[arr[index], arr[index + 1]] = [arr[index + 1], arr[index]]
}

function updateField(index: number, field: string, value: unknown) {
  sections.value[index] = { ...sections.value[index], [field]: value }
}

function updateSlugs(index: number, value: string) {
  const slugs = value.split('\n').map(s => s.trim()).filter(Boolean)
  sections.value[index] = { ...sections.value[index], slugs }
}

function slugsText(sec: Section): string {
  const slugs = sec.slugs
  return Array.isArray(slugs) ? slugs.join('\n') : ''
}

const previewRef = ref<HTMLIFrameElement | null>(null)
const previewLoading = ref(false)

// Preview origin for opening in new tab
const previewUrl = import.meta.env.DEV ? 'http://localhost:4444/' : '/'

function save() {
  doSave(async () => {
    await updateHomeSections(sections.value)
    original.value = JSON.stringify(sections.value)
    // Also refresh the preview after saving
    await renderPreview()
  })
}

// The preview endpoint writes _home-preview.html to the output directory.
// In dev mode, load through /_preview/ proxy to stay same-origin.
const previewPageUrl = import.meta.env.DEV
  ? '/_preview/_home-preview.html'
  : '/_home-preview.html'

async function renderPreview() {
  previewLoading.value = true
  try {
    // POST sections → server renders and writes _home-preview.html
    await previewHomeSections(sections.value)
    // Load the rendered file in the iframe (cache-bust with timestamp)
    if (previewRef.value) {
      previewRef.value.src = previewPageUrl + '?_t=' + Date.now()
    }
  } catch (e) {
    console.error('Preview render failed:', e)
  } finally {
    previewLoading.value = false
  }
}

function openPreviewTab() {
  window.open(previewUrl, '_blank')
}
</script>

<template>
  <div class="split-layout">
    <!-- Editor panel -->
    <div class="editor-panel">
      <div class="sections-header">
        <div>
          <h1>Home Page</h1>
          <p class="sections-subtitle">Configure sections and preview the result live.</p>
        </div>
        <div class="sections-actions">
          <span v-if="saveStatus === 'saved'" class="text-xs text-emerald-600">Saved</span>
          <button
            class="preview-btn"
            :disabled="previewLoading"
            @click="renderPreview"
          >
            {{ previewLoading ? 'Rendering...' : 'Preview' }}
          </button>
          <button
            class="btn-primary"
            :disabled="!isDirty || saving"
            @click="save"
          >
            {{ saving ? 'Saving...' : 'Save' }}
          </button>
        </div>
      </div>

      <div v-if="error" class="sections-error">{{ error }}</div>

      <div v-if="loading" class="sections-loading">Loading...</div>

      <template v-else>
        <!-- Section list -->
        <div class="section-list">
          <div
            v-for="(sec, i) in sections"
            :key="i"
            class="section-card"
          >
            <div class="section-card-header">
              <span class="section-type-badge">{{ typeLabel(sec.type as string) }}</span>
              <div class="section-card-controls">
                <button class="ctrl-btn" :disabled="i === 0" @click="moveUp(i)" title="Move up">
                  <div class="i-carbon-chevron-up"></div>
                </button>
                <button class="ctrl-btn" :disabled="i === sections.length - 1" @click="moveDown(i)" title="Move down">
                  <div class="i-carbon-chevron-down"></div>
                </button>
                <button class="ctrl-btn ctrl-btn--danger" @click="removeSection(i)" title="Remove">
                  <div class="i-carbon-trash-can"></div>
                </button>
              </div>
            </div>

            <!-- Section-specific fields -->
            <div v-if="fieldsFor(sec.type as string).length > 0" class="section-fields">
              <div
                v-for="field in fieldsFor(sec.type as string)"
                :key="field.name"
                class="section-field"
              >
                <label>{{ field.label }}</label>
                <template v-if="field.field_type === 'textarea'">
                  <textarea
                    :value="(sec[field.name] as string) || ''"
                    @input="updateField(i, field.name, ($event.target as HTMLTextAreaElement).value)"
                    rows="3"
                  ></textarea>
                </template>
                <template v-else-if="field.field_type === 'number'">
                  <input
                    type="number"
                    :value="sec[field.name] ?? field.default ?? ''"
                    @input="updateField(i, field.name, Number(($event.target as HTMLInputElement).value))"
                  />
                </template>
                <template v-else-if="field.field_type === 'slugs'">
                  <textarea
                    :value="slugsText(sec)"
                    @input="updateSlugs(i, ($event.target as HTMLTextAreaElement).value)"
                    rows="3"
                    placeholder="space/category/post (one per line)"
                  ></textarea>
                </template>
                <template v-else>
                  <input
                    type="text"
                    :value="(sec[field.name] as string) || ''"
                    @input="updateField(i, field.name, ($event.target as HTMLInputElement).value)"
                  />
                </template>
              </div>
            </div>
          </div>
        </div>

        <!-- Add section -->
        <div class="add-section">
          <span class="add-section-label">Add section:</span>
          <div class="add-section-types">
            <button
              v-for="t in sectionTypes"
              :key="t.name"
              class="add-section-btn"
              @click="addSection(t.name)"
            >
              + {{ t.label }}
            </button>
          </div>
        </div>
      </template>
    </div>

    <!-- Live preview panel -->
    <div class="preview-panel">
      <div class="preview-toolbar">
        <span class="preview-url">Homepage Preview</span>
        <div class="preview-actions">
          <button class="preview-action" @click="renderPreview" title="Re-render preview">
            <div class="i-carbon-renew text-sm"></div>
          </button>
          <button class="preview-action" @click="openPreviewTab" title="Open live site in new tab">
            <div class="i-carbon-launch text-sm"></div>
          </button>
        </div>
      </div>
      <div v-if="previewLoading" class="preview-loading">Rendering preview...</div>
      <iframe
        ref="previewRef"
        class="preview-iframe"
      ></iframe>
    </div>
  </div>
</template>

<style scoped>
/* ── Split layout ──────────────────────────────────────────────── */
.split-layout {
  display: flex;
  height: 100%;
  overflow: hidden;
}

.editor-panel {
  width: 420px;
  flex-shrink: 0;
  overflow-y: auto;
  padding: 1.25rem;
  border-right: 1px solid #e5e7eb;
  background: #f9fafb;
}

.preview-panel {
  flex: 1;
  display: flex;
  flex-direction: column;
  min-width: 0;
  background: #fff;
  position: relative;
}

/* ── Preview toolbar ───────────────────────────────────────────── */
.preview-toolbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0.4rem 0.75rem;
  background: #f9fafb;
  border-bottom: 1px solid #e5e7eb;
  flex-shrink: 0;
}
.preview-url {
  font-size: 0.72rem;
  font-family: monospace;
  color: #6b7280;
}
.preview-actions {
  display: flex;
  gap: 0.25rem;
}
.preview-action {
  background: none;
  border: none;
  color: #9ca3af;
  cursor: pointer;
  padding: 0.25rem;
  border-radius: 0.25rem;
  display: flex;
  align-items: center;
  justify-content: center;
  transition: all 0.15s;
}
.preview-action:hover { color: #6366f1; background: #eef2ff; }

.preview-btn {
  display: flex;
  align-items: center;
  gap: 0.35rem;
  font-size: 0.78rem;
  font-weight: 500;
  padding: 0.35rem 0.75rem;
  border-radius: 0.375rem;
  border: 1px solid #c7d2fe;
  background: #fff;
  color: #6366f1;
  cursor: pointer;
  transition: all 0.15s;
}
.preview-btn:hover { background: #eef2ff; border-color: #a5b4fc; }
.preview-btn:disabled { opacity: 0.5; cursor: default; }

.preview-loading {
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 2rem;
  color: #9ca3af;
  font-size: 0.8rem;
  position: absolute;
  inset: 0;
  top: 30px;
  background: rgba(255,255,255,0.8);
  z-index: 1;
}

.preview-iframe {
  flex: 1;
  width: 100%;
  border: none;
}

/* ── Editor header ─────────────────────────────────────────────── */
.sections-header {
  display: flex;
  justify-content: space-between;
  align-items: flex-start;
  margin-bottom: 1rem;
}

.sections-header h1 {
  font-size: 1.1rem;
  font-weight: 600;
  color: #1a1a1a;
  margin: 0;
}

.sections-subtitle {
  font-size: 0.72rem;
  color: #6b7280;
  margin: 0.2rem 0 0;
}

.sections-actions {
  display: flex;
  align-items: center;
  gap: 0.5rem;
}

.sections-error {
  padding: 0.5rem 0.75rem;
  background: #fef2f2;
  border: 1px solid #fecaca;
  border-radius: 0.375rem;
  color: #b91c1c;
  font-size: 0.78rem;
  margin-bottom: 0.75rem;
}

.sections-loading {
  text-align: center;
  padding: 3rem;
  color: #9ca3af;
  font-size: 0.875rem;
}

/* ── Section cards ─────────────────────────────────────────────── */
.section-list {
  display: flex;
  flex-direction: column;
  gap: 0.6rem;
  margin-bottom: 1rem;
}

.section-card {
  border: 1px solid #e5e7eb;
  border-radius: 0.5rem;
  background: #fff;
  overflow: hidden;
}

.section-card-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0.4rem 0.6rem;
  background: #f9fafb;
  border-bottom: 1px solid #f3f4f6;
}

.section-type-badge {
  font-size: 0.68rem;
  font-weight: 600;
  color: #4338ca;
  background: #eef2ff;
  padding: 0.1rem 0.4rem;
  border-radius: 0.25rem;
}

.section-card-controls {
  display: flex;
  gap: 0.2rem;
}

.ctrl-btn {
  background: none;
  border: 1px solid transparent;
  border-radius: 0.25rem;
  padding: 0.15rem;
  cursor: pointer;
  color: #6b7280;
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 0.9rem;
}
.ctrl-btn:hover:not(:disabled) { background: #f3f4f6; color: #111; }
.ctrl-btn:disabled { opacity: 0.3; cursor: default; }
.ctrl-btn--danger:hover:not(:disabled) { background: #fef2f2; color: #b91c1c; }

/* ── Section fields ────────────────────────────────────────────── */
.section-fields {
  padding: 0.6rem;
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
}

.section-field label {
  display: block;
  font-size: 0.62rem;
  font-weight: 500;
  color: #6b7280;
  margin-bottom: 0.15rem;
  text-transform: uppercase;
  letter-spacing: 0.03em;
}

.section-field input,
.section-field textarea {
  width: 100%;
  padding: 0.3rem 0.45rem;
  border: 1px solid #d1d5db;
  border-radius: 0.25rem;
  font-size: 0.78rem;
  background: #fff;
  outline: none;
  font-family: inherit;
  box-sizing: border-box;
}
.section-field input:focus,
.section-field textarea:focus {
  border-color: #6366f1;
}

/* ── Add section ───────────────────────────────────────────────── */
.add-section {
  display: flex;
  align-items: center;
  gap: 0.6rem;
  flex-wrap: wrap;
}

.add-section-label {
  font-size: 0.7rem;
  color: #6b7280;
  font-weight: 500;
}

.add-section-types {
  display: flex;
  gap: 0.35rem;
  flex-wrap: wrap;
}

.add-section-btn {
  font-size: 0.68rem;
  padding: 0.25rem 0.5rem;
  border: 1px dashed #d1d5db;
  border-radius: 0.375rem;
  background: #fff;
  color: #4b5563;
  cursor: pointer;
  transition: all 0.15s;
}
.add-section-btn:hover {
  border-color: #6366f1;
  color: #4338ca;
  background: #eef2ff;
}
</style>
