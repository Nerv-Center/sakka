import { describe, it, expect, afterEach } from 'vitest'
import { mount } from '@vue/test-utils'
import EditorSidebar from './EditorSidebar.vue'

// Cleanup any DOM nodes the component teleports into body between tests.
afterEach(() => {
  document.body.innerHTML = ''
})

describe('EditorSidebar', () => {
  // ── open=false ────────────────────────────────────────────────────────────

  it('renders nothing when open=false (inline)', () => {
    const w = mount(EditorSidebar, {
      props: { open: false, placement: 'inline', side: 'left' },
      attachTo: document.body,
    })
    expect(w.find('aside').exists()).toBe(false)
    expect(document.body.querySelector('aside')).toBeNull()
  })

  it('renders nothing when open=false (floating)', () => {
    const w = mount(EditorSidebar, {
      props: { open: false, placement: 'floating', side: 'left' },
      attachTo: document.body,
    })
    expect(w.find('aside').exists()).toBe(false)
    expect(document.body.querySelector('.editor-sidebar-floating')).toBeNull()
  })

  // ── inline placements ─────────────────────────────────────────────────────

  it('renders inline left aside with correct classes', () => {
    const w = mount(EditorSidebar, {
      props: { open: true, placement: 'inline', side: 'left' },
      attachTo: document.body,
    })
    const aside = w.find('aside')
    expect(aside.exists()).toBe(true)
    expect(aside.classes()).toContain('editor-sidebar')
    expect(aside.classes()).toContain('editor-sidebar-inline')
    expect(aside.classes()).toContain('side-left')
    expect(aside.classes()).not.toContain('side-right')
  })

  it('renders inline right aside with correct classes', () => {
    const w = mount(EditorSidebar, {
      props: { open: true, placement: 'inline', side: 'right' },
      attachTo: document.body,
    })
    const aside = w.find('aside')
    expect(aside.classes()).toContain('editor-sidebar-inline')
    expect(aside.classes()).toContain('side-right')
    expect(aside.classes()).not.toContain('side-left')
  })

  // ── pinned placements ─────────────────────────────────────────────────────

  it('renders pinned left aside with correct classes', () => {
    const w = mount(EditorSidebar, {
      props: { open: true, placement: 'pinned', side: 'left' },
      attachTo: document.body,
    })
    const aside = w.find('aside')
    expect(aside.exists()).toBe(true)
    expect(aside.classes()).toContain('editor-sidebar')
    expect(aside.classes()).toContain('editor-sidebar-pinned')
    expect(aside.classes()).toContain('side-left')
  })

  it('renders pinned right aside with correct classes', () => {
    const w = mount(EditorSidebar, {
      props: { open: true, placement: 'pinned', side: 'right' },
      attachTo: document.body,
    })
    const aside = w.find('aside')
    expect(aside.classes()).toContain('editor-sidebar-pinned')
    expect(aside.classes()).toContain('side-right')
  })

  // ── floating placement ────────────────────────────────────────────────────

  it('floating renders backdrop and aside via Teleport into body', () => {
    mount(EditorSidebar, {
      props: { open: true, placement: 'floating', side: 'left' },
      attachTo: document.body,
    })
    expect(document.body.querySelector('.editor-sidebar-floating-backdrop')).not.toBeNull()
    const aside = document.body.querySelector('.editor-sidebar-floating')
    expect(aside).not.toBeNull()
    expect(aside!.classList.contains('side-left')).toBe(true)
  })

  it('floating right: aside has side-right class', () => {
    mount(EditorSidebar, {
      props: { open: true, placement: 'floating', side: 'right' },
      attachTo: document.body,
    })
    const aside = document.body.querySelector('.editor-sidebar-floating')
    expect(aside).not.toBeNull()
    expect(aside!.classList.contains('side-right')).toBe(true)
  })

  it('clicking backdrop emits close', async () => {
    const w = mount(EditorSidebar, {
      props: { open: true, placement: 'floating', side: 'left' },
      attachTo: document.body,
    })
    const backdrop = document.body.querySelector<HTMLElement>('.editor-sidebar-floating-backdrop')
    expect(backdrop).not.toBeNull()
    await backdrop!.click()
    expect(w.emitted('close')).toHaveLength(1)
  })

  it('clicking the floating aside itself does NOT emit close (click.stop)', async () => {
    const w = mount(EditorSidebar, {
      props: { open: true, placement: 'floating', side: 'left' },
      attachTo: document.body,
    })
    const aside = document.body.querySelector<HTMLElement>('.editor-sidebar-floating')
    expect(aside).not.toBeNull()
    await aside!.click()
    expect(w.emitted('close')).toBeFalsy()
  })

  // ── slot content ──────────────────────────────────────────────────────────

  it('renders default slot content in inline placement', () => {
    const w = mount(EditorSidebar, {
      props: { open: true, placement: 'inline', side: 'left' },
      slots: { default: '<span class="slot-child">hello</span>' },
      attachTo: document.body,
    })
    expect(w.find('.slot-child').exists()).toBe(true)
  })

  it('renders default slot content in pinned placement', () => {
    const w = mount(EditorSidebar, {
      props: { open: true, placement: 'pinned', side: 'right' },
      slots: { default: '<span class="slot-child">hello</span>' },
      attachTo: document.body,
    })
    expect(w.find('.slot-child').exists()).toBe(true)
  })

  it('renders default slot content in floating placement', () => {
    mount(EditorSidebar, {
      props: { open: true, placement: 'floating', side: 'left' },
      slots: { default: '<span class="slot-child">hello</span>' },
      attachTo: document.body,
    })
    expect(document.body.querySelector('.slot-child')).not.toBeNull()
  })

  it('renders default slot content in pinned left placement', () => {
    const w = mount(EditorSidebar, {
      props: { open: true, placement: 'pinned', side: 'left' },
      slots: { default: '<span class="slot-child">hello</span>' },
      attachTo: document.body,
    })
    expect(w.find('.slot-child').exists()).toBe(true)
  })

  // ── width prop ────────────────────────────────────────────────────────────

  it('applies default width of 240px as inline style', () => {
    const w = mount(EditorSidebar, {
      props: { open: true, placement: 'inline', side: 'left' },
      attachTo: document.body,
    })
    expect(w.find('aside').attributes('style')).toContain('240px')
  })

  it('applies custom width as inline style', () => {
    const w = mount(EditorSidebar, {
      props: { open: true, placement: 'inline', side: 'left', width: 320 },
      attachTo: document.body,
    })
    expect(w.find('aside').attributes('style')).toContain('320px')
  })

  it('applies default width in pinned placement', () => {
    const w = mount(EditorSidebar, {
      props: { open: true, placement: 'pinned', side: 'right' },
      attachTo: document.body,
    })
    expect(w.find('aside').attributes('style')).toContain('240px')
  })
})
