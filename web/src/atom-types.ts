import type { Component } from 'vue'

/** Lazy-loaded Vue component import. */
export type LazyComponent = () => Promise<{ default: Component } | Component>

/** Atom category — drives sidebar grouping. */
export type AtomCategory = 'content' | 'appearance' | 'configure' | 'system'

/** Minimum role required to access an atom. Binary: 'admin' or 'user'. */
export type RequiredRole = 'user' | 'admin'

/** Bundle identifier — only built-in IDs for MVP. */
export type BundleId = 'admin' | 'editor' | 'mod'

/** Per-bundle view of an atom. */
export interface AtomViews {
  /** Required — every atom has an admin view (the existing component). */
  admin: LazyComponent
  /** Optional — editor bundle uses this if defined, else falls back to admin. */
  editor?: LazyComponent
  /** Optional — moderation bundle (V2). */
  mod?: LazyComponent
}

/** A registered atom. */
export interface Atom {
  /** Stable identifier (URL segment): 'posts', 'media', 'firewall', ... */
  id: string
  /** i18n key for the sidebar label (e.g., 'nav.posts'). */
  label: string
  /** UnoCSS icon class (e.g., 'i-carbon-document'). */
  icon: string
  /** Sidebar grouping. */
  category: AtomCategory
  /** Minimum role to see this atom. */
  requiredRole: RequiredRole
  /** Components for each view context. */
  views: AtomViews
  /** When true, the page owns its scroll container (editors with fixed
   *  headers, sticky-preview layouts). Omit for ordinary content pages — the
   *  bundle layout provides the scroll container so they can't forget it. */
  ownScroll?: boolean
}

/** A bundle: a named workspace that lists atoms and their preferred view. */
export interface Bundle {
  id: BundleId
  /** Display label for the bundle switcher. */
  label: string
  /** Ordered atom IDs that appear in the sidebar. */
  atoms: string[]
  /** Which view to render for atoms in this bundle. */
  preferredView: 'admin' | 'editor' | 'mod'
  /**
   * When set, clicking this bundle navigates directly to this route instead
   * of rendering the atom sidebar. The atoms array is kept as an admin
   * escape hatch (direct URL navigation still works).
   */
  directRoute?: string
}
