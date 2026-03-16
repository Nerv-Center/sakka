<script setup lang="ts">
import { ref, onMounted } from 'vue'
import EditorDialog from '@/components/ui/EditorDialog.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import { getUserPreferences, updateUserPreferences } from '@/api/client'

const emit = defineEmits<{ close: []; change: []; 'clear-cache': [] }>()

const sidebarMode = ref<'inline' | 'floating'>('inline')
const sidebarSide = ref<'left' | 'right'>('right')
const splitLocked = ref(false)
const splitRatio = ref(50)
const previewLayout = ref<'split' | 'tab'>('split')
const wordWrap = ref(false)
const fontSize = ref(13)

// Key mapping: localStorage key → preference key (same names for simplicity)
const PREF_KEYS = {
  'sakka-sidebar-mode': 'sidebar-mode',
  'sakka-sidebar-side': 'sidebar-side',
  'sakka-editor-split-locked': 'split-locked',
  'sakka-editor-split': 'split-ratio',
  'sakka-editor-preview-layout': 'preview-layout',
  'sakka-editor-wordwrap': 'word-wrap',
  'sakka-editor-fontsize': 'font-size',
} as const

function loadFromMap(prefs: Record<string, string>) {
  sidebarMode.value = (prefs['sidebar-mode'] as any) || 'inline'
  sidebarSide.value = (prefs['sidebar-side'] as any) || 'right'
  splitLocked.value = prefs['split-locked'] === '1'
  splitRatio.value = parseFloat(prefs['split-ratio'] ?? '50')
  previewLayout.value = (prefs['preview-layout'] as any) || 'split'
  wordWrap.value = prefs['word-wrap'] === '1'
  fontSize.value = parseInt(prefs['font-size'] ?? '13', 10)
}

onMounted(async () => {
  // Load from localStorage first (fast)
  const local: Record<string, string> = {}
  for (const [lsKey, prefKey] of Object.entries(PREF_KEYS)) {
    const val = localStorage.getItem(lsKey)
    if (val) local[prefKey] = val
  }
  loadFromMap(local)

  // Then try to load from API (authoritative, overrides local)
  try {
    const { preferences } = await getUserPreferences()
    if (Object.keys(preferences).length > 0) {
      loadFromMap(preferences)
      // Sync API values back to localStorage
      for (const [lsKey, prefKey] of Object.entries(PREF_KEYS)) {
        if (preferences[prefKey]) localStorage.setItem(lsKey, preferences[prefKey])
      }
      emit('change')
    }
  } catch {
    // API unavailable — localStorage values are fine
  }
})

let saveTimer: ReturnType<typeof setTimeout> | null = null

function set(key: string, value: string) {
  // Write to localStorage immediately (fast local cache)
  localStorage.setItem(key, value)
  emit('change')

  // Debounce API save (batch rapid changes like slider drags)
  if (saveTimer) clearTimeout(saveTimer)
  saveTimer = setTimeout(saveToApi, 500)
}

function saveToApi() {
  const prefs: Record<string, string> = {}
  for (const [lsKey, prefKey] of Object.entries(PREF_KEYS)) {
    const val = localStorage.getItem(lsKey)
    if (val) prefs[prefKey] = val
  }
  updateUserPreferences(prefs).catch(() => {})
}

function setSidebarMode(mode: 'inline' | 'floating') { sidebarMode.value = mode; set('sakka-sidebar-mode', mode) }
function setSidebarSide(side: 'left' | 'right') { sidebarSide.value = side; set('sakka-sidebar-side', side) }
function setSplitLocked(locked: boolean) { splitLocked.value = locked; set('sakka-editor-split-locked', locked ? '1' : '0') }
function setSplitRatio(ratio: number) { splitRatio.value = Math.max(15, Math.min(85, ratio)); set('sakka-editor-split', String(splitRatio.value)) }
function resetSplit() { setSplitRatio(50); setSplitLocked(false) }
function setPreviewLayout(layout: 'split' | 'tab') { previewLayout.value = layout; set('sakka-editor-preview-layout', layout) }
function setWordWrap(wrap: boolean) { wordWrap.value = wrap; set('sakka-editor-wordwrap', wrap ? '1' : '0') }
function setFontSize(size: number) { fontSize.value = Math.max(10, Math.min(24, size)); set('sakka-editor-fontsize', String(fontSize.value)) }

// Tab state
type SettingsTab = 'layout' | 'editor'
const activeTab = ref<SettingsTab>('layout')
</script>

<template>
  <EditorDialog title="Editor Settings" size="lg" @close="emit('close')">
    <div class="space-y-5">
      <!-- Live layout preview -->
      <div class="rounded-lg border border-gray-200 bg-gray-50/50 p-3">
        <div class="flex flex-col rounded-md border border-gray-300 bg-white overflow-hidden shadow-sm relative" style="height: 110px">
          <!-- Top bar -->
          <div class="h-3.5 bg-gray-100 border-b border-gray-200 flex items-center px-1.5 gap-1 shrink-0">
            <div class="w-1.5 h-1.5 rounded-full bg-gray-300"></div>
            <div class="w-8 h-1 rounded bg-gray-200"></div>
            <div class="flex-1"></div>
            <div class="w-1.5 h-1.5 rounded bg-gray-300"></div>
            <div class="w-1.5 h-1.5 rounded bg-gray-300"></div>
            <div class="w-6 h-1.5 rounded bg-indigo-200"></div>
          </div>
          <!-- Header -->
          <div class="h-4 border-b border-gray-100 flex items-center px-1.5 shrink-0">
            <div class="w-16 h-1.5 rounded bg-gray-200"></div>
          </div>
          <!-- Format bar -->
          <div class="h-3 border-b border-gray-100 flex items-center px-1.5 gap-1 shrink-0">
            <div class="w-2 h-1 rounded bg-gray-200"></div>
            <div class="w-2 h-1 rounded bg-gray-200"></div>
            <div class="w-2 h-1 rounded bg-gray-200"></div>
          </div>
          <!-- Tab bar (tab mode only) -->
          <div v-if="previewLayout === 'tab'" class="h-3.5 border-b border-gray-200 flex items-center px-1.5 gap-2 shrink-0">
            <div class="px-1 border-b border-indigo-400"><div class="w-4 h-1 rounded bg-indigo-300"></div></div>
            <div class="w-4 h-1 rounded bg-gray-200"></div>
          </div>
          <!-- Body -->
          <div class="flex-1 flex overflow-hidden relative">
            <!-- Sidebar left (inline) -->
            <div v-if="sidebarMode === 'inline' && sidebarSide === 'left'" class="w-7 shrink-0 border-r border-gray-200 bg-amber-50 flex flex-col items-center pt-1 gap-1">
              <div class="w-3 h-1 rounded bg-amber-200"></div>
              <div class="w-3 h-1 rounded bg-amber-100"></div>
            </div>
            <!-- Editor pane -->
            <div
              class="bg-[#1e1e2e] flex flex-col p-1 gap-0.5"
              :style="previewLayout === 'split' ? { flex: splitRatio + ' 1 0%' } : { flex: 1 }"
            >
              <div class="h-0.5 rounded bg-[#585b70]" :style="{ width: wordWrap ? '100%' : '70%' }"></div>
              <div class="h-0.5 rounded bg-[#6c7086]" :style="{ width: wordWrap ? '90%' : '110%' }"></div>
              <div class="h-0.5 rounded bg-[#585b70]" :style="{ width: '50%' }"></div>
              <div class="h-0.5 rounded bg-[#6c7086]" :style="{ width: wordWrap ? '80%' : '95%' }"></div>
            </div>
            <!-- Split handle + preview (split mode only) -->
            <template v-if="previewLayout === 'split'">
              <div class="w-0.5 bg-indigo-200 shrink-0"></div>
              <div class="bg-white flex flex-col p-1 gap-0.5" :style="{ flex: (100 - splitRatio) + ' 1 0%' }">
                <div class="w-8 h-1 rounded bg-gray-800"></div>
                <div class="w-10 h-0.5 rounded bg-gray-200"></div>
                <div class="w-6 h-3 rounded bg-gray-100"></div>
              </div>
            </template>
            <!-- Sidebar right (inline) -->
            <div v-if="sidebarMode === 'inline' && sidebarSide === 'right'" class="w-7 shrink-0 border-l border-gray-200 bg-amber-50 flex flex-col items-center pt-1 gap-1">
              <div class="w-3 h-1 rounded bg-amber-200"></div>
              <div class="w-3 h-1 rounded bg-amber-100"></div>
            </div>
          </div>
          <!-- Floating sidebar (full height) -->
          <div
            v-if="sidebarMode === 'floating'"
            class="absolute top-0 bottom-0 bg-white border border-amber-300 shadow-md rounded flex flex-col items-center justify-center gap-1"
            :class="sidebarSide === 'left' ? 'left-0' : 'right-0'"
            style="width: 24px; z-index: 2"
          >
            <div class="w-3 h-1 rounded bg-amber-200"></div>
            <div class="w-3 h-1 rounded bg-amber-100"></div>
          </div>
          <!-- Status bar -->
          <div class="h-2.5 bg-[#1e1e2e] border-t border-[#313244] flex items-center px-1.5 shrink-0">
            <div class="w-1 h-1 rounded-full bg-emerald-400"></div>
          </div>
        </div>
      </div>

      <!-- Tab strip -->
      <div class="flex border-b border-gray-200 -mx-4 px-4">
        <button
          class="px-4 py-2 text-xs border-b-2 bg-transparent border-none cursor-pointer transition-colors"
          :class="activeTab === 'layout'
            ? 'border-b-indigo-500 text-indigo-600 font-medium'
            : 'border-b-transparent text-gray-400 hover:text-gray-600'"
          @click="activeTab = 'layout'"
        >
          Layout
        </button>
        <button
          class="px-4 py-2 text-xs border-b-2 bg-transparent border-none cursor-pointer transition-colors"
          :class="activeTab === 'editor'
            ? 'border-b-indigo-500 text-indigo-600 font-medium'
            : 'border-b-transparent text-gray-400 hover:text-gray-600'"
          @click="activeTab = 'editor'"
        >
          Editor
        </button>
      </div>

      <!-- Layout tab -->
      <div v-if="activeTab === 'layout'" class="space-y-6">
        <!-- Sidebar -->
        <div>
          <h3 class="text-[11px] font-semibold text-gray-400 uppercase tracking-wider mb-3">Sidebar</h3>
          <div class="space-y-4">
            <div class="flex items-center justify-between">
              <div>
                <div class="text-sm text-gray-700">Mode</div>
                <div class="text-xs text-gray-400 mt-0.5">Inline takes editor space. Floating overlays.</div>
              </div>
              <div class="flex rounded-md border border-gray-200 overflow-hidden">
                <button class="px-3.5 py-1.5 text-xs border-none cursor-pointer transition-colors" :class="sidebarMode === 'inline' ? 'bg-indigo-50 text-indigo-600 font-medium' : 'bg-white text-gray-500 hover:bg-gray-50'" @click="setSidebarMode('inline')">Inline</button>
                <button class="px-3.5 py-1.5 text-xs border-none border-l border-gray-200 cursor-pointer transition-colors" :class="sidebarMode === 'floating' ? 'bg-indigo-50 text-indigo-600 font-medium' : 'bg-white text-gray-500 hover:bg-gray-50'" @click="setSidebarMode('floating')">Floating</button>
              </div>
            </div>
            <div class="flex items-center justify-between">
              <div class="text-sm text-gray-700">Position</div>
              <div class="flex rounded-md border border-gray-200 overflow-hidden">
                <button class="px-3.5 py-1.5 text-xs border-none cursor-pointer transition-colors" :class="sidebarSide === 'left' ? 'bg-indigo-50 text-indigo-600 font-medium' : 'bg-white text-gray-500 hover:bg-gray-50'" @click="setSidebarSide('left')">Left</button>
                <button class="px-3.5 py-1.5 text-xs border-none border-l border-gray-200 cursor-pointer transition-colors" :class="sidebarSide === 'right' ? 'bg-indigo-50 text-indigo-600 font-medium' : 'bg-white text-gray-500 hover:bg-gray-50'" @click="setSidebarSide('right')">Right</button>
              </div>
            </div>
          </div>
        </div>

        <!-- Preview -->
        <div>
          <h3 class="text-[11px] font-semibold text-gray-400 uppercase tracking-wider mb-3">Preview</h3>
          <div class="space-y-4">
            <div class="flex items-center justify-between">
              <div>
                <div class="text-sm text-gray-700">Layout</div>
                <div class="text-xs text-gray-400 mt-0.5">Split: side by side. Tab: full-width swap.</div>
              </div>
              <div class="flex rounded-md border border-gray-200 overflow-hidden">
                <button class="px-3.5 py-1.5 text-xs border-none cursor-pointer transition-colors" :class="previewLayout === 'split' ? 'bg-indigo-50 text-indigo-600 font-medium' : 'bg-white text-gray-500 hover:bg-gray-50'" @click="setPreviewLayout('split')">Split</button>
                <button class="px-3.5 py-1.5 text-xs border-none border-l border-gray-200 cursor-pointer transition-colors" :class="previewLayout === 'tab' ? 'bg-indigo-50 text-indigo-600 font-medium' : 'bg-white text-gray-500 hover:bg-gray-50'" @click="setPreviewLayout('tab')">Tab</button>
              </div>
            </div>
          </div>
        </div>

        <!-- Split -->
        <div>
          <h3 class="text-[11px] font-semibold text-gray-400 uppercase tracking-wider mb-3">Editor / Preview Split</h3>
          <div class="space-y-4">
            <div class="flex items-center justify-between">
              <div>
                <div class="text-sm text-gray-700">Lock ratio</div>
                <div class="text-xs text-gray-400 mt-0.5">Prevents accidental drag resizing.</div>
              </div>
              <ToggleSwitch :model-value="splitLocked" @update:model-value="setSplitLocked" />
            </div>
            <div>
              <div class="flex items-center justify-between mb-2">
                <div class="text-sm text-gray-700">Ratio</div>
                <span class="text-xs text-gray-400 font-mono bg-gray-50 px-1.5 py-0.5 rounded">{{ splitRatio }}%</span>
              </div>
              <input type="range" :value="splitRatio" min="15" max="85" step="1" class="w-full accent-indigo-500" @input="setSplitRatio(Number(($event.target as HTMLInputElement).value))" />
              <div class="flex justify-between text-[10px] text-gray-400 mt-1">
                <span>Editor</span>
                <button class="text-indigo-400 hover:text-indigo-600 bg-transparent border-none cursor-pointer text-[10px] p-0" @click="resetSplit">Reset to 50/50</button>
                <span>Preview</span>
              </div>
            </div>
          </div>
        </div>
      </div>

      <!-- Editor tab -->
      <div v-if="activeTab === 'editor'" class="space-y-6">
        <div>
          <h3 class="text-[11px] font-semibold text-gray-400 uppercase tracking-wider mb-3">Code Editor</h3>
          <div class="space-y-4">
            <div class="flex items-center justify-between">
              <div>
                <div class="text-sm text-gray-700">Word wrap</div>
                <div class="text-xs text-gray-400 mt-0.5">Wrap long lines instead of horizontal scroll.</div>
              </div>
              <ToggleSwitch :model-value="wordWrap" @update:model-value="setWordWrap" />
            </div>
            <div>
              <div class="flex items-center justify-between mb-2">
                <div class="text-sm text-gray-700">Font size</div>
                <span class="text-xs text-gray-400 font-mono bg-gray-50 px-1.5 py-0.5 rounded">{{ fontSize }}px</span>
              </div>
              <input type="range" :value="fontSize" min="10" max="24" step="1" class="w-full accent-indigo-500" @input="setFontSize(Number(($event.target as HTMLInputElement).value))" />
              <div class="flex justify-between text-[10px] text-gray-400 mt-1">
                <span>10px</span>
                <button class="text-indigo-400 hover:text-indigo-600 bg-transparent border-none cursor-pointer text-[10px] p-0" @click="setFontSize(13)">Reset to 13px</button>
                <span>24px</span>
              </div>
            </div>
          </div>
        </div>

        <!-- Cache -->
        <div>
          <h3 class="text-[11px] font-semibold text-gray-400 uppercase tracking-wider mb-3">Cache</h3>
          <div class="flex items-center justify-between">
            <div>
              <div class="text-sm text-gray-700">Preview cache</div>
              <div class="text-xs text-gray-400 mt-0.5">Cached previews load instantly. Max 20 posts.</div>
            </div>
            <button
              class="px-3 py-1.5 text-xs rounded-md border border-gray-200 text-gray-500 bg-white hover:bg-gray-50 hover:border-red-200 hover:text-red-500 cursor-pointer transition-colors"
              @click="emit('clear-cache')"
            >Clear all</button>
          </div>
        </div>
      </div>
    </div>
  </EditorDialog>
</template>
