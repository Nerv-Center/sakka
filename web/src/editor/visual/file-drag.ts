// Files dragged over the writing view. Node views that keep other events to themselves let these through,
// so a file dropped on a picture, a table or an upload placeholder is taken by the view.
const FILE_DRAG_EVENTS = ['dragenter', 'dragover', 'dragleave', 'drop']

/** Whether `event` is a drag of files over the view; `dragstart`, `dragend` and drags without files are not. */
export function isFileDrag(event: Event): boolean {
  if (!FILE_DRAG_EVENTS.includes(event.type)) return false
  const types = (event as DragEvent).dataTransfer?.types
  return !!types && Array.from(types).includes('Files')
}
