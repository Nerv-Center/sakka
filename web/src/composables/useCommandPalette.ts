import { ref } from 'vue'
import { listReadablePosts, listSpaces } from '@/api/client'
import type { PostEntry, SpaceInfo } from '@/api/types'

const paletteOpen = ref(false)
const palettePosts = ref<PostEntry[]>([])
const paletteSpaces = ref<SpaceInfo[]>([])
let paletteLoaded = false

async function open(): Promise<void> {
  if (!paletteLoaded) {
    try {
      const [posts, spaces] = await Promise.all([listReadablePosts(), listSpaces()])
      palettePosts.value = posts
      paletteSpaces.value = spaces
      paletteLoaded = true
    } catch (e) {
      console.warn('[palette] failed to load initial data:', e)
    }
  }
  paletteOpen.value = true
}

function close(): void {
  paletteOpen.value = false
}

function toggle(): void {
  if (paletteOpen.value) close()
  else open()
}

/**
 * Module-singleton command palette state. Mounted once in App.vue so the
 * palette is available regardless of layout (bundle routes + bare-layout
 * routes like the editor). Anywhere can call `useCommandPalette().toggle()`.
 */
export function useCommandPalette() {
  return {
    paletteOpen,
    palettePosts,
    paletteSpaces,
    open,
    close,
    toggle,
  }
}
