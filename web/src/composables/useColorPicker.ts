import { ref, watch } from 'vue'
import { usePopover } from 'mood-web/vue'
import { classifyValue } from '@/utils/css-vars'

/**
 * One color picker shared by many swatches: `openPicker` names the value it
 * edits, or is null while closed. The caller binds `pickerPanel` to the
 * picker's panel, rendered in place, and passes the pressed swatch, a
 * `<button type="button">`, to togglePicker. mood-web treats that swatch as
 * the trigger while the picker is open from it: the picker sits next to it,
 * a press on it closes the picker, Escape returns focus to it. Escape and a
 * press outside close the picker and clear `openPicker`; setting
 * `openPicker` to null closes it too.
 */
export function useColorPicker() {
  const openPicker = ref<string | null>(null)
  const pickerPanel = ref<HTMLElement | null>(null)

  const { controller } = usePopover(pickerPanel, ref(null), {
    offset: 4,
    onToggle: (open) => { if (!open) openPicker.value = null },
  })

  watch(openPicker, (name) => {
    if (name === null) controller.value?.close()
  })

  /**
   * Opens the picker for `name` next to `swatch`, moves it there from another
   * swatch, or closes it when it is open for `name`. Decided from the live
   * popover state: openPicker learns of a close (Escape, a press outside)
   * only one task later.
   */
  function togglePicker(name: string, swatch: HTMLElement) {
    const popover = controller.value
    if (!popover) return
    if (popover.isOpen && openPicker.value === name) {
      popover.close()
      openPicker.value = null
      return
    }
    openPicker.value = name
    popover.toggle({ source: swatch })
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
