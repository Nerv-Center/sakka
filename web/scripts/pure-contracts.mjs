import ts from 'typescript'

/** Let unused generated schemas disappear without changing their validation.
 * Wrap the whole initializer so nested factory arguments are not retained as
 * side effects. Registry setup outside the initializer stays executable.
 * Use syntax positions rather than text replacement: schema descriptions can
 * themselves contain TypeScript examples.
 */
export function pureContracts(code) {
  const source = ts.createSourceFile('contract.ts', code, ts.ScriptTarget.Latest, true)
  let result = code
  for (const statement of [...source.statements].reverse()) {
    if (!ts.isVariableStatement(statement)
      || !statement.modifiers?.some(modifier => modifier.kind === ts.SyntaxKind.ExportKeyword)) continue
    for (const declaration of [...statement.declarationList.declarations].reverse()) {
      const initializer = declaration.initializer
      if (!initializer) continue
      const start = initializer.getStart(source)
      result = result.slice(0, start) + '/* @__PURE__ */ (() => ('
        + result.slice(start, initializer.end) + '))()' + result.slice(initializer.end)
    }
  }
  return result
}
