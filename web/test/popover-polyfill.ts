/**
 * The popover API for happy-dom, which has none, so that mood-web's real combobox and popover run in unit tests.
 * Registered in the vitest `setupFiles`, so every test file has it. `showPopover()` and `hidePopover()` mark the
 * element open or closed, send `beforetoggle` at once and `toggle` one task later (a timer, as the browser's event
 * comes after the current task) with `newState` and `oldState`, and `matches(':popover-open')` answers from that
 * mark. Light dismiss, the top layer and placement are not emulated.
 */
// Test files that run in a node environment have no DOM to patch.
if (typeof HTMLElement !== 'undefined') {
  const proto = HTMLElement.prototype as unknown as Record<string, unknown>
  const shown = new WeakSet<Element>()
  const originalMatches = Element.prototype.matches

  function send(el: Element, type: string, oldState: string, newState: string) {
    el.dispatchEvent(Object.assign(new Event(type), { oldState, newState }))
  }

  proto.showPopover = function (this: HTMLElement) {
    if (shown.has(this)) return
    send(this, 'beforetoggle', 'closed', 'open')
    shown.add(this)
    setTimeout(() => send(this, 'toggle', 'closed', 'open'), 0)
  }
  proto.hidePopover = function (this: HTMLElement) {
    if (!shown.has(this)) return
    send(this, 'beforetoggle', 'open', 'closed')
    shown.delete(this)
    setTimeout(() => send(this, 'toggle', 'open', 'closed'), 0)
  }
  Element.prototype.matches = function (this: Element, selector: string) {
    return selector === ':popover-open' ? shown.has(this) : originalMatches.call(this, selector)
  }
}
