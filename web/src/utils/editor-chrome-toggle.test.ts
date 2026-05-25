import { describe, it, expect } from 'vitest'
import { applyChromeToggle, type ChromeToggleInput } from './editor-chrome-toggle'

const base: ChromeToggleInput = {
  outlineOpen: false,
  navigatorOpen: false,
  outlinePlacement: 'pinned',
  outlineSide: 'left',
  isLiveMode: true,
}

describe('applyChromeToggle — pinned-LEFT slot sharing (live mode)', () => {
  it('opens outline and closes navigator when outline is triggered with navigator open', () => {
    const result = applyChromeToggle({ ...base, navigatorOpen: true }, 'outline')
    expect(result).toEqual({ outlineOpen: true, navigatorOpen: false })
  })

  it('opens navigator and closes outline when navigator is triggered with outline open', () => {
    const result = applyChromeToggle({ ...base, outlineOpen: true }, 'navigator')
    expect(result).toEqual({ outlineOpen: false, navigatorOpen: true })
  })

  it('does not re-open the other panel when closing one', () => {
    const closeOutline = applyChromeToggle({ ...base, outlineOpen: true }, 'outline')
    expect(closeOutline).toEqual({ outlineOpen: false, navigatorOpen: false })
    const closeNavigator = applyChromeToggle({ ...base, navigatorOpen: true }, 'navigator')
    expect(closeNavigator).toEqual({ outlineOpen: false, navigatorOpen: false })
  })
})

describe('applyChromeToggle — no slot conflict', () => {
  it('does not close navigator when outline is pinned-RIGHT', () => {
    const result = applyChromeToggle(
      { ...base, navigatorOpen: true, outlineSide: 'right' },
      'outline',
    )
    expect(result).toEqual({ outlineOpen: true, navigatorOpen: true })
  })

  it('does not close navigator when outline is floating', () => {
    const result = applyChromeToggle(
      { ...base, navigatorOpen: true, outlinePlacement: 'floating' },
      'outline',
    )
    expect(result).toEqual({ outlineOpen: true, navigatorOpen: true })
  })

  it('does not close navigator when outline is inline', () => {
    const result = applyChromeToggle(
      { ...base, navigatorOpen: true, outlinePlacement: 'inline' },
      'outline',
    )
    expect(result).toEqual({ outlineOpen: true, navigatorOpen: true })
  })

  it('does not close outline when navigator opens but outline is pinned-RIGHT', () => {
    const result = applyChromeToggle(
      { ...base, outlineOpen: true, outlineSide: 'right' },
      'navigator',
    )
    expect(result).toEqual({ outlineOpen: true, navigatorOpen: true })
  })
})

describe('applyChromeToggle — non-live mode', () => {
  it('does not force navigator closed even when outline opens in pinned-LEFT', () => {
    // Navigator only renders in live mode anyway, but the function should
    // remain conservative outside live mode rather than assume slot ownership.
    const result = applyChromeToggle(
      { ...base, navigatorOpen: true, isLiveMode: false },
      'outline',
    )
    expect(result).toEqual({ outlineOpen: true, navigatorOpen: true })
  })
})
