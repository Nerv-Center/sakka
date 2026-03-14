import { ref, onBeforeUnmount } from 'vue'
import { classifyValue } from '../utils/css-vars'

export function useColorPicker() {
  const openPicker = ref<string | null>(null)
  let closeFn: (() => void) | null = null
  let rafId: number | null = null

  function togglePicker(name: string) {
    if (openPicker.value === name) {
      openPicker.value = null
      closeFn?.()
      closeFn = null
      return
    }

    // Clean up any pending RAF or previous handler before opening a new picker
    if (rafId !== null) cancelAnimationFrame(rafId)
    closeFn?.()
    closeFn = null

    openPicker.value = name

    // Defer so the current click doesn't trigger the close handler
    rafId = requestAnimationFrame(() => {
      rafId = null
      const handler = (e: MouseEvent) => {
        const picker = document.querySelector('[data-color-picker]')
        if (picker && picker.contains(e.target as Node)) return
        openPicker.value = null
        document.removeEventListener('mousedown', handler)
        closeFn = null
      }
      document.addEventListener('mousedown', handler)
      closeFn = () => document.removeEventListener('mousedown', handler)
    })
  }

  function handlePickerChange(
    name: string,
    color: string | { hex: string; hex8?: string },
    applyFn: (name: string, hex: string) => void,
  ) {
    // vue-color preserves the input format: since we pass a hex string,
    // it emits a hex string back (not an object with .hex/.hex8 props)
    const hex = typeof color === 'string' ? color
      : color.hex8 ? color.hex8.slice(0, 7)
      : color.hex
    if (hex && classifyValue(hex) === 'color') {
      applyFn(name, hex)
    }
  }

  function cleanup() {
    if (rafId !== null) cancelAnimationFrame(rafId)
    closeFn?.()
  }

  onBeforeUnmount(cleanup)

  return { openPicker, togglePicker, handlePickerChange, cleanup }
}
