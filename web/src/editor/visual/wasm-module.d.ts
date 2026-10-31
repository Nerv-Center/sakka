declare module 'sakka-editor-syntax-wasm' {
  export default function init(): Promise<{ memory: WebAssembly.Memory }>
  export class WasmEditorSource {
    static validateOpen(requestJson: string): void
    constructor(requestJson: string)
    apply(requestJson: string): string
    project(): string
    free(): void
  }
}
