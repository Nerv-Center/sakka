import { ref, watch } from 'vue'
import { usePopover } from 'mood-web/vue'
import type { Anchor } from 'mood-web'
import { classifyValue } from '@/utils/css-vars'

/**
 * One color picker shared by many swatches: `openPicker` names the value it
 * edits, or is null while closed. The caller binds `pickerPanel` to the
 * picker's panel, rendered in place; mood-web shows it next to the swatch
 * that opened it and closes it on Escape and a press outside, which clears
 * `openPicker`. Setting `openPicker` to null closes it too.
 */
export function useColorPicker() {
  const openPicker = ref<string | null>(null)
  const pickerPanel = ref<HTMLElement | null>(null)
  // Replaced by the pressed swatch before every open.
  let anchor: Anchor = { x: 0, y: 0 }

  const { controller } = usePopover(pickerPanel, ref(null), {
    anchor: () => anchor,
    offset: 4,
    onToggle: (open) => { if (!open) openPicker.value = null },
  })

  // After the render, so the panel holds the new picker when it is placed.
  watch(openPicker, (name) => {
    const popover = controller.value
    if (!popover) return
    if (name === null) popover.close()
    else if (popover.isOpen) popover.reposition()
    else popover.open()
  }, { flush: 'post' })

  /** Opens the picker for `name` next to `swatch`, or closes it when it is already open for `name`. */
  function togglePicker(name: string, swatch: HTMLElement) {
    if (openPicker.value === name) {
      openPicker.value = null
      return
    }
    anchor = swatch
    openPicker.value = name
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

  return { openPicker, pickerPanel, togglePicker, handlePickerChange }
}
