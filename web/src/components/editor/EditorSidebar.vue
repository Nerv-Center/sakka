<script setup lang="ts">
withDefaults(defineProps<{
  /** Show or hide. The parent computes the predicate (kind, focus mode, etc.) */
  open: boolean
  /** How the rail is anchored. Inline = part of the editor's column flow.
   *  Floating = overlay with backdrop. Pinned = window-chrome column outside
   *  the editor's flex parent. */
  placement: 'inline' | 'floating' | 'pinned'
  /** Which side of the editor column the rail sits on. */
  side: 'left' | 'right'
  /** Fixed width in pixels. Default 240. */
  width?: number
}>(), {
  width: 240,
})

const emit = defineEmits<{ close: [] }>()
</script>

<template>
  <!-- Nothing renders when closed -->
  <template v-if="!open" />

  <!-- Inline: in-flow aside inside the editor's flex row -->
  <aside
    v-else-if="placement === 'inline'"
    class="editor-sidebar editor-sidebar-inline"
    :class="`side-${side}`"
    :style="{ width: `${width}px` }"
  >
    <slot />
  </aside>

  <!-- Floating: Teleport + backdrop (escapes nested overflow:hidden ancestors) -->
  <Teleport v-else-if="placement === 'floating'" to="body">
    <div class="editor-sidebar-floating-backdrop" @click="emit('close')"></div>
    <aside
      class="editor-sidebar editor-sidebar-floating"
      :class="`side-${side}`"
      role="complementary"
      @click.stop
    >
      <slot />
    </aside>
  </Teleport>

  <!-- Pinned: in-flow aside in the page-level flex, outside the editor column.
       The parent EditorDocument arranges the page-level flex so pinned-left/right
       sit beside the main editor column. -->
  <aside
    v-else
    class="editor-sidebar editor-sidebar-pinned"
    :class="`side-${side}`"
    :style="{ width: `${width}px` }"
  >
    <slot />
  </aside>
</template>

<style>
/* Floating sidebar overlay (VS Code-style).
   Teleported to body so it escapes the editor's nested overflow:hidden
   ancestors. Position offsets are relative to viewport — top below the
   topbar (~48px), left after the rail (~52px) when docked-left.
   Backdrop captures clicks outside the panel to close it.
   Note: these are NOT scoped because the component is Teleported to body,
   outside the Vue component tree's scoped-attribute domain. */
.editor-sidebar-floating-backdrop {
  position: fixed;
  top: 48px;
  left: 52px;
  right: 0;
  bottom: 0;
  z-index: 50;
}

.editor-sidebar-floating {
  position: fixed;
  top: 48px;
  bottom: 0;
  width: 260px;
  background: var(--admin-surface);
  z-index: 51;
  display: flex;
  flex-direction: column;
  box-shadow: 0 0 0 1px var(--admin-border),
              0 16px 48px -8px rgba(0, 0, 0, 0.35);
}
.editor-sidebar-floating.side-left  { left: 52px; }
.editor-sidebar-floating.side-right { right: 0; }

/* Pinned aside is a flex child of EditorDocument's row-flex root, so it
   stretches to full viewport height automatically. Make it an inner
   flex column so its slotted content (OutlinePanel, EditorMetaRail,
   NavigatorPanel) can fill the height instead of collapsing to
   content size and exposing the page background below. */
.editor-sidebar-pinned {
  display: flex;
  flex-direction: column;
  align-self: stretch;
  background: var(--admin-surface);
}

/* OutlinePanel ships with its own fixed width + side borders for the
   inline (docked) mode. Inside the floating shell we want it to fill
   the shell, and the shell's elevation already provides the boundary. */
.editor-sidebar-floating .outline-panel {
  width: 100% !important;
  border-left: none !important;
  border-right: none !important;
}
</style>
