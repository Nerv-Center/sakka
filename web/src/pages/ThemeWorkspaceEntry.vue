<script setup lang="ts">
// Theme-workspace entry dispatcher. A theme that declares an editable token
// surface (a token-delta theme like terminal) opens in the manifest-driven
// customize editor; a self-contained theme opens in the classic style editor.
// This avoids sending token themes — which have no own style.css — to the
// style editor, which would 404 on their stylesheet.
import { onMounted } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { getThemeManifest } from '../api/client'

const route = useRoute()
const router = useRouter()

onMounted(async () => {
  const slug = String(route.params.slug)
  let target = `/admin/themes/${slug}/style`
  try {
    const manifest = await getThemeManifest(slug)
    if (Object.keys(manifest.editable ?? {}).length > 0) {
      target = `/admin/themes/${slug}/customize`
    }
  } catch {
    // No/invalid manifest → the classic style editor.
  }
  router.replace(target)
})
</script>

<template>
  <div class="p-8 text-sm text-gray-400">Opening theme…</div>
</template>
