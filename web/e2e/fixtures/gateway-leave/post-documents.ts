import { postFixture } from '../../../src/composables/visual-post/test-fixtures'
export type { PostDocumentState } from '../../../src/editor/visual/save-flight'
export const resolvePostDocument = async () => ({ kind: 'record' as const, document: postFixture() })
