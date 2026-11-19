/**
 * Central registry of localStorage key strings.
 *
 * Keys that are already defined as module-level constants in their own file
 * (e.g. useResizableSplit, useEditorLayout, AdminLayout, EditorSidebar,
 * useDraftAutosave) import from here so there is one canonical source of truth.
 *
 * Dynamic keys (draft keys that embed space/category/slug, StorageWidget keys
 * that embed a prop) are intentionally excluded — only static literals belong
 * here.
 */
export const STORAGE_KEYS = {
  // Auth
  TOKEN: 'sakka_token',

  // Editor UI toggles
  EDITOR_PREVIEW: 'sakka-editor-preview',
  EDITOR_SIDEBAR: 'sakka-editor-sidebar',
  EDITOR_METADATA: 'sakka-editor-metadata',
  EDITOR_PREVIEW_LAYOUT: 'sakka-editor-preview-layout',
  EDITOR_SPLIT: 'sakka-editor-split',
  EDITOR_SPLIT_LOCKED: 'sakka-editor-split-locked',
  EDITOR_WORDWRAP: 'sakka-editor-wordwrap',
  EDITOR_FONTSIZE: 'sakka-editor-fontsize',
  EDITOR_LINE_NUMBERS: 'sakka-editor-line-numbers',
  EDITOR_TAB_SIZE: 'sakka-editor-tab-size',
  EDITOR_SHOW_WHITESPACE: 'sakka-editor-show-whitespace',
  EDITOR_TAB_MOVES_FOCUS: 'sakka-editor-tab-moves-focus',
  EDITOR_VIM_MODE: 'sakka-editor-vim-mode',
  EDITOR_SPELL_CHECK: 'sakka-editor-spell-check',
  EDITOR_AUTOSAVE_INTERVAL: 'sakka-editor-autosave-interval',
  EDITOR_PASTE_MODE: 'sakka-editor-paste-mode',
  EDITOR_LAYOUT: 'sakka:editor-layout',

  // Sidebar
  SIDEBAR_MODE: 'sakka-sidebar-mode',
  SIDEBAR_SIDE: 'sakka-sidebar-side',
  SIDEBAR_TAB: 'sakka-sidebar-tab',

  // Navigation
  NAV_COLLAPSED: 'sakka_nav_collapsed',

  // Diff viewer
  DIFF_SIDE: 'sakka_diff_side',

  // Post table
  POST_COLUMNS: 'sakka-post-columns',

  // Draft (static new-post key only; per-post draft keys are dynamic)
  DRAFT_NEW: 'sakka:draft:new',

  // Editor meta rail section open/closed state
  META_RAIL_OUTLINE_OPEN: 'sakka-meta-rail-outline-open',
  META_RAIL_BACKLINKS_OPEN: 'sakka-meta-rail-backlinks-open',
  META_RAIL_FORWARD_LINKS_OPEN: 'sakka-meta-rail-forward-links-open',
  META_RAIL_NOTE_INFO_OPEN: 'sakka-meta-rail-note-info-open',
  META_RAIL_GRAPH_OPEN: 'sakka-meta-rail-graph-open',

  // Command palette
  PALETTE_SCOPE_LOCK: 'sakka:palette:scope-lock',

  // Navigator panel
  NAVIGATOR_OPEN: 'sakka:editor:navigator-open',
  NAVIGATOR_SECTIONS: 'sakka:navigator:sections',

  // Admin theme preferences
  ADMIN_THEME_SEED: 'admin-theme-seed',
  ADMIN_THEME_MODE: 'admin-theme-mode',
  ADMIN_RAIL_STYLE: 'admin-rail-style',
  ADMIN_FONT_DISPLAY: 'admin-font-display',
  ADMIN_BG_PRESET: 'admin-bg-preset',
  ADMIN_REDUCE_MOTION: 'admin-reduce-motion',
  ADMIN_CONTRAST: 'admin-contrast',
  ADMIN_FOCUS_RING: 'admin-focus-ring',
  EDITOR_THEME_OVERRIDE: 'editor-theme-override',
} as const
