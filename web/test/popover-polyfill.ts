/**
 * The popover API for happy-dom unit tests that run mood-web's real combobox, which has no popover API of its own.
 * `showPopover()` and `hidePopover()` mark the element open or closed, send `beforetoggle` at once and `toggle` one
 * task later with `newState` and `oldState`, as the browser does, and `matches(':popover-open')` answers from that
 * mark. Light dismiss, the top layer and placement are not emulated.
 *
 * Call `installPopoverPolyfill()` in a `beforeAll` and the returned function in an `afterAll`.
 */
export function installPopoverPolyfill(): () => void {
  const proto = HTMLElement.prototype as unknown as Record<string, unknown>
  const matchesProto = Element.prototype
  const saved = { show: proto.showPopover, hide: proto.hidePopover, matches: matchesProto.matches }
  const shown = new WeakSet<Element>()
  const send = (el: Element, type: string, oldState: string, newState: string) =>
    el.dispatchEvent(Object.assign(new Event(type), { oldState, newState }))

  proto.showPopover = function (this: HTMLElement) {
    if (shown.has(this)) return
    send(this, 'beforetoggle', 'closed', 'open')
    shown.add(this)
    queueMicrotask(() => send(this, 'toggle', 'closed', 'open'))
  }
  proto.hidePopover = function (this: HTMLElement) {
    if (!shown.has(this)) return
    send(this, 'beforetoggle', 'open', 'closed')
    shown.delete(this)
    queueMicrotask(() => send(this, 'toggle', 'open', 'closed'))
  }
  matchesProto.matches = function (this: Element, selector: string) {
    return selector === ':popover-open' ? shown.has(this) : saved.matches.call(this, selector)
  }
  return () => {
    proto.showPopover = saved.show
    proto.hidePopover = saved.hide
    matchesProto.matches = saved.matches
  }
}
