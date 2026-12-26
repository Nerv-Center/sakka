<script setup lang="ts">
// Adaptive theme editor dispatcher. One URL (/admin/themes/:slug) serves both
// kinds of theme through the same rich editor (FileThemeEditor). A manifest-
// driven theme (declaring editable tokens and/or structure variants, e.g.
// terminal) is opened in token mode — the editor loads a virtual stylesheet
// from the theme's tokens and saves token overrides instead of a file. A
// self-contained theme (its own static/style.css) is opened in file mode.
// Detection happens here, in-component, with no redirect.
import { ref, computed, onMounted, watch } from 'vue'
import { useRoute } from 'vue-router'
import { getThemeManifest } from '@/api/theme-manifest'
import type { ThemeManifest } from '@/api/client'
import FileThemeEditor from '@/pages/FileThemeEditor.vue'
import { useI18n } from 'vue-i18n'

const { t } = useI18n()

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
    <div class="px-8 py-5 bg-admin-surface border-b border-admin-border shrink-0">
      <h1 class="text-xl font-semibold text-admin-fg">{{ t('pages.themeEditorPage.loading') }}</h1>
    </div>
    <div class="flex-1 flex items-center justify-center">
      <span class="text-sm text-admin-muted">{{ t('pages.themeEditorPage.loadingTheme') }}</span>
    </div>
  </template>

  <FileThemeEditor v-else :token-mode="isManifestTheme" :manifest="manifest" />
</template>
