import { ref, onMounted, onUnmounted } from 'vue'

/**
 * Reactive wrapper around window.matchMedia.
 * Returns a ref that tracks whether the media query matches.
 *
 * Usage: `const isMobile = useBreakpoint('(max-width: 767px)')`
 */
export function useBreakpoint(query: string) {
  const matches = ref(false)
  let mql: MediaQueryList | null = null

  function update() { matches.value = mql?.matches ?? false }

  onMounted(() => {
    mql = window.matchMedia(query)
    matches.value = mql.matches
    mql.addEventListener('change', update)
  })

  onUnmounted(() => {
    mql?.removeEventListener('change', update)
  })

  return matches
}
