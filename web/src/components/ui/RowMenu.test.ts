import { afterEach, describe, expect, it } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import RowMenu from './RowMenu.vue'

enableAutoUnmount(afterEach)

// The popover reports a show or hide one task later, as the browser does.
const settle = async () => { await flushPromises(); await new Promise(resolve => setTimeout(resolve, 0)) }

const items = [
  { id: 'edit', label: 'Edit', icon: 'i-carbon-edit' },
  { id: 'move', label: 'Move' },
  { id: 'delete', label: 'Delete', icon: 'i-carbon-trash-can', danger: true },
]

// The browser opens a popover on a click through its popovertarget invoker, which happy-dom lacks, so the tests open
// the menu with ArrowDown on the trigger, which mood-web handles itself.
async function openMenu(w: Awaited<ReturnType<typeof mountMenu>>) {
  await w.get('button.icon-btn').trigger('keydown', { key: 'ArrowDown' })
  await settle()
}

async function mountMenu() {
  const w = mount(RowMenu, { props: { label: 'Actions for Post', items }, attachTo: document.body })
  await settle()
  return w
}

describe('RowMenu on the menu button', () => {
  it('is an icon button named by the label prop', async () => {
    const w = await mountMenu()
    const trigger = w.get('button.icon-btn')
    expect(trigger.attributes('aria-label')).toBe('Actions for Post')
    expect(trigger.get('span').classes()).toContain('i-carbon-overflow-menu-horizontal')
    expect(w.findAll('[role="menuitem"]').map(i => i.text())).toEqual(['Edit', 'Move', 'Delete'])
    expect(w.get('.panel-danger').text()).toBe('Delete')
  })

  it('opens on ArrowDown and focuses the first item', async () => {
    const w = await mountMenu()
    await openMenu(w)
    expect(w.get('button.icon-btn').attributes('aria-expanded')).toBe('true')
    expect(document.activeElement).toBe(w.findAll('[role="menuitem"]')[0]!.element)
  })

  it('wraps from the last item to the first on ArrowDown', async () => {
    const w = await mountMenu()
    await openMenu(w)
    const menuitems = w.findAll('[role="menuitem"]')
    const seen: (Element | null)[] = []
    for (let i = 0; i < 3; i++) {
      document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true, cancelable: true }))
      seen.push(document.activeElement)
    }
    expect(seen).toEqual([menuitems[1]!.element, menuitems[2]!.element, menuitems[0]!.element])
  })

  it('emits select with the item id on Enter and closes the menu', async () => {
    const w = await mountMenu()
    const trigger = w.get('button.icon-btn')
    await openMenu(w)
    const menuitems = w.findAll('[role="menuitem"]')
    await menuitems[1]!.trigger('keydown', { key: 'Enter' })
    await settle()
    expect(w.emitted('select')).toEqual([['move']])
    expect(trigger.attributes('aria-expanded')).not.toBe('true')
    expect(document.activeElement).toBe(trigger.element)
  })

  // A click opens the menu through the browser's popovertarget invoker, which happy-dom lacks: these check what the
  // click depends on, and what a click on an item does.
  it('links the trigger to the menu panel for a click', async () => {
    const w = await mountMenu()
    const trigger = w.get('button.icon-btn')
    const id = w.get('[role="menu"]').attributes('id')
    expect(id).toBeTruthy()
    expect((trigger.element as HTMLButtonElement).popoverTargetElement?.id).toBe(id)
    expect(trigger.attributes('aria-controls')).toBe(id)
  })

  it('emits select and closes the menu when an item is clicked', async () => {
    const w = await mountMenu()
    const trigger = w.get('button.icon-btn')
    await openMenu(w)
    ;(w.findAll('[role="menuitem"]')[1]!.element as HTMLElement).click()
    await settle()
    expect(w.emitted('select')).toEqual([['move']])
    expect(trigger.attributes('aria-expanded')).not.toBe('true')
  })

  // The browser closes an auto popover on Escape and drops the focus that was inside it; happy-dom does neither, so
  // the test does what the browser does and checks mood-web gives the focus back to the trigger.
  it('returns focus to the trigger when Escape closes the menu', async () => {
    const w = await mountMenu()
    const trigger = w.get('button.icon-btn')
    await openMenu(w)
    const menu = w.get('[role="menu"]').element as HTMLElement
    ;(document.activeElement as HTMLElement).blur()
    menu.hidePopover()
    await settle()
    expect(trigger.attributes('aria-expanded')).not.toBe('true')
    expect(document.activeElement).toBe(trigger.element)
    expect(w.emitted('select')).toBeUndefined()
  })
})
