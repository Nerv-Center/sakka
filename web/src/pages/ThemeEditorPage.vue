<script setup lang="ts">
// Adaptive theme editor dispatcher. One URL (/admin/themes/:slug) serves both
// kinds of theme: a manifest-driven theme (declaring editable tokens and/or
// structure variants, e.g. terminal) opens the token + structure workspace; a
// self-contained theme (its own static/style.css) opens the file editor. Token
// themes have no own style.css, so routing them to the file editor would 400 on
// the stylesheet — detection happens here, in-component, with no redirect.
import { ref, computed, onMounted, watch } from 'vue'
import { useRoute } from 'vue-router'
import { getThemeManifest, type ThemeManifest } from '@/api/client'
import ManifestThemeWorkspace from '@/pages/ManifestThemeWorkspace.vue'
import FileThemeEditor from '@/pages/FileThemeEditor.vue'

const route = useRoute()
const themeSlug = computed(() => String(route.params.slug || ''))

const manifest = ref<ThemeManifest | null>(null)
const loading = ref(true)

const isManifestTheme = computed(() => {
  const m = manifest.value
  return (
    !!m &&
    (Object.keys(m.editable ?? {}).length > 0 ||
      Object.keys(m.structure ?? {}).length > 0)
  )
})

async function detect() {
  loading.value = true
  manifest.value = null
  try {
    manifest.value = await getThemeManifest(themeSlug.value)
  } catch {
    // No/invalid manifest → file editor.
    manifest.value = null
  } finally {
    loading.value = false
  }
}

onMounted(detect)
watch(themeSlug, detect)
</script>

<template>
  <template v-if="loading">
    <div class="px-8 py-5 bg-white border-b border-gray-200 shrink-0">
      <h1 class="text-xl font-semibold text-gray-900">Loading...</h1>
    </div>
    <div class="flex-1 flex items-center justify-center">
      <span class="text-sm text-gray-400">Loading theme...</span>
    </div>
  </template>

  <ManifestThemeWorkspace v-else-if="isManifestTheme" :theme="themeSlug" />
  <FileThemeEditor v-else />
</template>
