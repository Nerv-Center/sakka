<script setup lang="ts">
import { ref, computed, watch, onMounted } from 'vue'
import type { FontFamily } from '../../api/types'

const props = defineProps<{
  modelValue: string
  families: FontFamily[]
  themeSlug: string
  readOnly: boolean
}>()

const emit = defineEmits<{
  'update:modelValue': [value: string]
}>()

const open = ref(false)
const customMode = ref(false)
const customValue = ref('')

const GENERIC_FALLBACKS = [
  { label: 'Sans-serif', value: 'sans-serif' },
  { label: 'Serif', value: 'serif' },
  { label: 'Monospace', value: 'monospace' },
  { label: 'System UI', value: 'system-ui' },
]

/** Extract the primary font name from a CSS font-family value. */
function primaryFont(value: string): string {
  // "Inter", -apple-system, ... → Inter
  // var(--font-sans) → var(--font-sans)
  const first = value.split(',')[0].trim()
  return first.replace(/^["']|["']$/g, '')
}

const displayName = computed(() => {
  const val = props.modelValue
  if (!val) return 'Select font...'
  // Check if it matches a generic
  const generic = GENERIC_FALLBACKS.find(f => val.trim() === f.value)
  if (generic) return generic.label
  // Check if it starts with an uploaded family name
  const name = primaryFont(val)
  const family = props.families.find(f => f.family === name)
  if (family) return family.family
  // Show raw value (truncated)
  return val.length > 30 ? val.slice(0, 30) + '…' : val
})

function selectFamily(family: FontFamily) {
  // Build CSS value: "FamilyName", sans-serif
  const value = `"${family.family}", sans-serif`
  emit('update:modelValue', value)
  open.value = false
}

function selectGeneric(fallback: { label: string; value: string }) {
  emit('update:modelValue', fallback.value)
  open.value = false
}

function applyCustom() {
  if (customValue.value.trim()) {
    emit('update:modelValue', customValue.value.trim())
  }
  customMode.value = false
  open.value = false
}

function enterCustomMode() {
  customValue.value = props.modelValue
  customMode.value = true
}

/** Dynamically inject @font-face for preview in the admin UI. */
const injectedFonts = ref(new Set<string>())

function ensureFontLoaded(family: FontFamily) {
  if (injectedFonts.value.has(family.family)) return
  // Find the best file (prefer woff2)
  const file = family.files.find(f => f.format === 'woff2') ?? family.files[0]
  if (!file) return

  const style = document.createElement('style')
  style.textContent = `@font-face {
  font-family: "${family.family}";
  src: url("/static/themes/${props.themeSlug}/fonts/${file.filename}") format("${file.format}");
  font-weight: ${file.weight};
  font-display: swap;
}`
  document.head.appendChild(style)
  injectedFonts.value.add(family.family)
}

onMounted(() => {
  props.families.forEach(ensureFontLoaded)
})

watch(() => props.families, (fams) => {
  fams.forEach(ensureFontLoaded)
})

function handleClickOutside(e: MouseEvent) {
  const el = (e.target as HTMLElement).closest('.font-picker')
  if (!el) {
    open.value = false
    customMode.value = false
  }
}

onMounted(() => {
  document.addEventListener('click', handleClickOutside)
})
</script>

<template>
  <div class="font-picker relative">
    <button
      type="button"
      class="w-full px-2 py-1.5 text-xs rounded-md border border-gray-300 bg-white text-left flex items-center justify-between gap-1 outline-none hover:border-gray-400 transition-colors"
      :class="readOnly ? 'cursor-default bg-gray-50 text-gray-400' : 'cursor-pointer'"
      :disabled="readOnly"
      @click.stop="open = !open"
    >
      <span
        class="truncate"
        :style="{ fontFamily: modelValue || 'inherit' }"
      >{{ displayName }}</span>
      <svg class="w-3 h-3 text-gray-400 shrink-0" :class="{ 'rotate-180': open }" viewBox="0 0 20 20" fill="currentColor">
        <path fill-rule="evenodd" d="M5.23 7.21a.75.75 0 011.06.02L10 11.168l3.71-3.938a.75.75 0 111.08 1.04l-4.25 4.5a.75.75 0 01-1.08 0l-4.25-4.5a.75.75 0 01.02-1.06z" clip-rule="evenodd" />
      </svg>
    </button>

    <div
      v-if="open"
      class="absolute z-50 top-full left-0 mt-1 w-64 bg-white border border-gray-200 rounded-lg shadow-lg overflow-hidden"
    >
      <!-- Custom value mode -->
      <template v-if="customMode">
        <div class="p-2">
          <label class="text-[10px] text-gray-400 uppercase tracking-wide mb-1 block">Custom CSS value</label>
          <input
            v-model="customValue"
            type="text"
            class="w-full px-2 py-1.5 text-xs rounded-md border border-gray-300 font-mono bg-white outline-none focus:border-indigo-400"
            placeholder='"My Font", serif'
            @keydown.enter="applyCustom"
          >
          <div class="flex gap-1 mt-1.5">
            <button
              class="flex-1 px-2 py-1 text-xs rounded bg-indigo-500 text-white hover:bg-indigo-600"
              @click="applyCustom"
            >Apply</button>
            <button
              class="px-2 py-1 text-xs rounded border border-gray-300 text-gray-600 hover:bg-gray-50"
              @click="customMode = false"
            >Cancel</button>
          </div>
        </div>
      </template>

      <template v-else>
        <div class="max-h-64 overflow-y-auto">
          <!-- Uploaded fonts -->
          <template v-if="families.length > 0">
            <div class="px-2 pt-2 pb-1">
              <span class="text-[10px] text-gray-400 uppercase tracking-wide">Theme fonts</span>
            </div>
            <button
              v-for="fam in families"
              :key="fam.family"
              class="w-full px-3 py-1.5 text-left text-sm hover:bg-gray-50 flex items-center justify-between transition-colors"
              :class="{ 'bg-indigo-50 text-indigo-700': primaryFont(modelValue) === fam.family }"
              @click="selectFamily(fam)"
            >
              <span :style="{ fontFamily: `'${fam.family}', sans-serif` }">{{ fam.family }}</span>
              <span class="text-[10px] text-gray-300 ml-2 shrink-0">
                {{ fam.files.length }} file{{ fam.files.length > 1 ? 's' : '' }}
              </span>
            </button>
          </template>

          <!-- Generic fallbacks -->
          <div class="px-2 pt-2 pb-1" :class="{ 'border-t border-gray-100': families.length > 0 }">
            <span class="text-[10px] text-gray-400 uppercase tracking-wide">Generic</span>
          </div>
          <button
            v-for="fb in GENERIC_FALLBACKS"
            :key="fb.value"
            class="w-full px-3 py-1.5 text-left text-sm hover:bg-gray-50 transition-colors"
            :class="{ 'bg-indigo-50 text-indigo-700': modelValue.trim() === fb.value }"
            :style="{ fontFamily: fb.value }"
            @click="selectGeneric(fb)"
          >{{ fb.label }}</button>
        </div>

        <!-- Custom option -->
        <div class="border-t border-gray-100">
          <button
            class="w-full px-3 py-1.5 text-left text-xs text-gray-500 hover:bg-gray-50 hover:text-gray-700 transition-colors"
            @click="enterCustomMode"
          >
            Custom value…
          </button>
        </div>
      </template>
    </div>
  </div>
</template>
