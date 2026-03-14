<script setup lang="ts">
import { ref, computed, onMounted, onBeforeUnmount } from 'vue'
import { getHomeSections, updateHomeSections, triggerBuild } from '../api/client'

const loading = ref(true)
const saving = ref(false)
const error = ref('')
const saveMsg = ref('')

type Section = Record<string, unknown>
type SectionTypeDef = { name: string; label: string; fields: { name: string; label: string; field_type: string; default?: unknown }[] }

const sections = ref<Section[]>([])
const original = ref('')
const sectionTypes = ref<SectionTypeDef[]>([])

const isDirty = computed(() => JSON.stringify(sections.value) !== original.value)

onMounted(async () => {
  try {
    const data = await getHomeSections()
    sections.value = data.sections
    sectionTypes.value = data.types
    original.value = JSON.stringify(data.sections)
  } catch (e: any) {
    error.value = e.message || 'Failed to load home sections'
  } finally {
    loading.value = false
  }
})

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

let saveTimer: ReturnType<typeof setTimeout> | null = null

async function save() {
  saving.value = true
  saveMsg.value = ''
  error.value = ''
  if (saveTimer) clearTimeout(saveTimer)
  try {
    await updateHomeSections(sections.value)
    original.value = JSON.stringify(sections.value)
    saveMsg.value = 'Saved! Rebuilding site...'
    saveTimer = setTimeout(() => { saveMsg.value = '' }, 3000)
  } catch (e: any) {
    error.value = e.message || 'Failed to save'
  } finally {
    saving.value = false
  }
}

onBeforeUnmount(() => { if (saveTimer) clearTimeout(saveTimer) })
</script>

<template>
  <div class="sections-page">
    <div class="sections-header">
      <div>
        <h1>Home Page</h1>
        <p class="sections-subtitle">Configure the sections displayed on your site's home page.</p>
      </div>
      <div class="sections-actions">
        <span v-if="saveMsg" class="text-xs text-emerald-600">{{ saveMsg }}</span>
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
              <button class="btn-icon" :disabled="i === 0" @click="moveUp(i)" title="Move up">
                <div class="i-carbon-chevron-up"></div>
              </button>
              <button class="btn-icon" :disabled="i === sections.length - 1" @click="moveDown(i)" title="Move down">
                <div class="i-carbon-chevron-down"></div>
              </button>
              <button class="btn-icon btn-icon--danger" @click="removeSection(i)" title="Remove">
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
</template>

<style scoped>
.sections-page {
  max-width: 48rem;
  margin: 0 auto;
  padding: 2rem 1.5rem;
}

.sections-header {
  display: flex;
  justify-content: space-between;
  align-items: flex-start;
  margin-bottom: 1.5rem;
}

.sections-header h1 {
  font-size: 1.25rem;
  font-weight: 600;
  color: #1a1a1a;
  margin: 0;
}

.sections-subtitle {
  font-size: 0.8rem;
  color: #6b7280;
  margin: 0.25rem 0 0;
}

.sections-actions {
  display: flex;
  align-items: center;
  gap: 0.75rem;
}

.sections-error {
  padding: 0.5rem 0.75rem;
  background: #fef2f2;
  border: 1px solid #fecaca;
  border-radius: 0.375rem;
  color: #b91c1c;
  font-size: 0.8rem;
  margin-bottom: 1rem;
}

.sections-loading {
  text-align: center;
  padding: 3rem;
  color: #9ca3af;
  font-size: 0.875rem;
}

.section-list {
  display: flex;
  flex-direction: column;
  gap: 0.75rem;
  margin-bottom: 1.5rem;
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
  padding: 0.6rem 0.75rem;
  background: #f9fafb;
  border-bottom: 1px solid #f3f4f6;
}

.section-type-badge {
  font-size: 0.75rem;
  font-weight: 600;
  color: #4338ca;
  background: #eef2ff;
  padding: 0.15rem 0.5rem;
  border-radius: 0.25rem;
}

.section-card-controls {
  display: flex;
  gap: 0.25rem;
}

.btn-icon {
  background: none;
  border: 1px solid transparent;
  border-radius: 0.25rem;
  padding: 0.2rem;
  cursor: pointer;
  color: #6b7280;
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 1rem;
}
.btn-icon:hover:not(:disabled) { background: #f3f4f6; color: #111; }
.btn-icon:disabled { opacity: 0.3; cursor: default; }
.btn-icon--danger:hover:not(:disabled) { background: #fef2f2; color: #b91c1c; }

.section-fields {
  padding: 0.75rem;
  display: flex;
  flex-direction: column;
  gap: 0.6rem;
}

.section-field label {
  display: block;
  font-size: 0.7rem;
  font-weight: 500;
  color: #6b7280;
  margin-bottom: 0.2rem;
  text-transform: uppercase;
  letter-spacing: 0.03em;
}

.section-field input,
.section-field textarea {
  width: 100%;
  padding: 0.35rem 0.5rem;
  border: 1px solid #d1d5db;
  border-radius: 0.25rem;
  font-size: 0.8rem;
  background: #fff;
  outline: none;
  font-family: inherit;
  box-sizing: border-box;
}
.section-field input:focus,
.section-field textarea:focus {
  border-color: #6366f1;
}

.add-section {
  display: flex;
  align-items: center;
  gap: 0.75rem;
  flex-wrap: wrap;
}

.add-section-label {
  font-size: 0.75rem;
  color: #6b7280;
  font-weight: 500;
}

.add-section-types {
  display: flex;
  gap: 0.4rem;
  flex-wrap: wrap;
}

.add-section-btn {
  font-size: 0.72rem;
  padding: 0.3rem 0.6rem;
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
