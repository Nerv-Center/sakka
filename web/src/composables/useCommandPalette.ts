import { ref } from 'vue'
import { listSpaces } from '@/api/client'
import { listEveryReadablePost } from '@/api/post-lists'
import type { PostEntry, SpaceInfo } from '@/api/types'

const paletteOpen = ref(false)
const palettePosts = ref<PostEntry[]>([])
const paletteSpaces = ref<SpaceInfo[]>([])
const palettePostsLoading = ref(false)
let paletteLoaded = false
let loading: { spaces: Promise<void>; all: Promise<void> } | undefined

function load() {
  palettePostsLoading.value = true
  const posts = listEveryReadablePost()
    .then(list => { palettePosts.value = list })
    .finally(() => { palettePostsLoading.value = false })
  const spaces = listSpaces().then(list => { paletteSpaces.value = list })
  const all = Promise.all([posts, spaces]).then(
    () => { paletteLoaded = true },
    e => { console.warn('[palette] failed to load initial data:', e) },
  ).finally(() => { loading = undefined })
  return { spaces, all }
}

/** Opens once the spaces are there, which the palette reads when it opens. The posts of a large site take longer and follow. */
async function open(): Promise<void> {
  if (paletteLoaded) {
    paletteOpen.value = true
    return
  }
  const { spaces, all } = loading ??= load()
  await spaces.catch(() => { /* `all` reports it. */ })
  paletteOpen.value = true
  await all
}

function close(): void {
  paletteOpen.value = false
}

/**
 * Module-singleton command palette state. Mounted once in App.vue so the
 * palette is available regardless of layout (bundle routes + bare-layout
 * routes like the editor). Anywhere can call `useCommandPalette().open()`.
 */
export function useCommandPalette() {
  return {
    paletteOpen,
    palettePosts,
    palettePostsLoading,
    paletteSpaces,
    open,
    close,
  }
}
