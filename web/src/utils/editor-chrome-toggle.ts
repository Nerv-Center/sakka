export type ChromeToggleInput = {
  outlineOpen: boolean
  navigatorOpen: boolean
  outlinePlacement: 'inline' | 'floating' | 'pinned'
  outlineSide: 'left' | 'right'
  isLiveMode: boolean
}

export type ChromeToggleResult = {
  outlineOpen: boolean
  navigatorOpen: boolean
}

/**
 * Outline rail and NavigatorPanel both want the pinned-LEFT slot in live mode
 * (notes/wiki). Without coordination, the outline silently no-ops when the
 * navigator owns the slot — the user toggles outline, the flag flips, the
 * outline's `!hasLeftNavigator` predicate suppresses it, and nothing visible
 * changes. Compute the next open state so the two behave like sibling menus:
 * opening one closes the other when (and only when) they would share a slot.
 *
 * Other placements (right, floating, inline) don't conflict with the
 * navigator, so they coexist freely.
 */
export function applyChromeToggle(
  input: ChromeToggleInput,
  trigger: 'outline' | 'navigator',
): ChromeToggleResult {
  const sharesLeftSlot =
    input.outlinePlacement === 'pinned' &&
    input.outlineSide === 'left' &&
    input.isLiveMode

  if (trigger === 'outline') {
    const outlineOpen = !input.outlineOpen
    const navigatorOpen = outlineOpen && sharesLeftSlot ? false : input.navigatorOpen
    return { outlineOpen, navigatorOpen }
  }

  const navigatorOpen = !input.navigatorOpen
  const outlineOpen = navigatorOpen && sharesLeftSlot ? false : input.outlineOpen
  return { outlineOpen, navigatorOpen }
}
