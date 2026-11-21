declare module 'sakka-editor-syntax-wasm' {
  export default function init(): Promise<{ memory: WebAssembly.Memory }>
  /** Loads the module from bytes already read, as the tests do in Node. */
  export function initSync(module: { module: BufferSource | WebAssembly.Module }): { memory: WebAssembly.Memory }
  export class WasmEditorSource {
    static validateOpen(requestJson: string): void
    constructor(requestJson: string)
    apply(requestJson: string): string
    project(): string
    free(): void
  }
}
declare module 'sakka-post-file-wasm' {
  export default function init(): Promise<unknown>
  /** Loads the module from bytes already read, as the tests do in Node. */
  export function initSync(module: { module: BufferSource | WebAssembly.Module }): unknown
  /** The post file the server would store for a draft given as JSON. Throws the reason as a string when the draft is refused. */
  export function documentFile(draftJson: string): string
}
