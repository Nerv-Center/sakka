import { computed, nextTick, onBeforeUnmount, ref, useId, watch, type Ref } from 'vue'

/**
 * Opens a tooltip for a button on pointer hover (after 300 ms) and on keyboard focus, and closes it on
 * Escape, scroll, resize and pointer leave. Bind `events` and `describedby` to the button and render a
 * `ButtonTooltip` with `visible`, `id` and `position`. `when` limits when the tooltip may open, for a
 * button that has nothing to say in some states.
 */
export function useButtonTooltip(button: Ref<HTMLElement | null>, options: { when?: () => boolean } = {}) {
  const visible = ref(false)
  const position = ref({ left: '0px', top: '0px' })
  const id = useId()
  let timer: ReturnType<typeof setTimeout> | undefined

  function cancelTimer() { clearTimeout(timer); timer = undefined }
  function hide() { cancelTimer(); visible.value = false }
  async function show() {
    cancelTimer()
    if (options.when && !options.when()) return
    visible.value = true
    await nextTick()
    const tooltip = document.getElementById(id)
    if (!visible.value || !button.value || !tooltip) return
    const anchor = button.value.getBoundingClientRect()
    const bounds = tooltip.getBoundingClientRect()
    const gutter = 8
    const below = anchor.bottom + gutter
    position.value = {
      left: `${Math.max(gutter, Math.min(anchor.left, window.innerWidth - bounds.width - gutter))}px`,
      top: `${Math.max(gutter, below + bounds.height <= window.innerHeight - gutter ? below : anchor.top - bounds.height - gutter)}px`,
    }
  }
  function pointerEnter(event: PointerEvent) {
    if (event.pointerType === 'touch') return
    cancelTimer()
    timer = setTimeout(show, 300)
  }
  function pointerLeave() {
    cancelTimer()
    if (document.activeElement !== button.value) timer = setTimeout(hide, 100)
  }
  function escape(event: KeyboardEvent) {
    if (event.key !== 'Escape') return
    event.preventDefault()
    event.stopPropagation()
    hide()
  }
  function removeListeners() {
    document.removeEventListener('keydown', escape, true)
    window.removeEventListener('resize', hide)
    window.removeEventListener('scroll', hide, true)
  }
  watch(visible, open => {
    removeListeners()
    if (open) {
      document.addEventListener('keydown', escape, true)
      window.addEventListener('resize', hide)
      window.addEventListener('scroll', hide, true)
    }
  })
  onBeforeUnmount(() => { cancelTimer(); removeListeners() })

  return {
    visible,
    id,
    position,
    /** The tooltip element's id while it is open, for the button's `aria-describedby`. */
    describedby: computed(() => visible.value ? id : undefined),
    events: { pointerenter: pointerEnter, pointerleave: pointerLeave, focus: show, blur: hide },
    hide,
    cancelTimer,
    pointerLeave,
  }
}
