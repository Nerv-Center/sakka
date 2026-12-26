import ts from 'typescript'

function extendedOneOf(statement) {
  if (!ts.isExpressionStatement(statement) || !ts.isCallExpression(statement.expression)) return false
  const { expression, arguments: args } = statement.expression
  return ts.isPropertyAccessExpression(expression)
    && ts.isIdentifier(expression.expression) && expression.expression.text === 'TypeRegistry'
    && expression.name.text === 'Set'
    && args.length > 0 && ts.isStringLiteral(args[0]) && args[0].text === 'ExtendedOneOf'
}

/** Let unused generated schemas disappear without changing their validation.
 * Wrap the whole initializer so nested factory arguments are not retained as
 * side effects. Work from syntax positions since descriptions can contain code.
 */
export function pureContracts(code) {
  const source = ts.createSourceFile('contract.ts', code, ts.ScriptTarget.Latest, true)
  const registrations = source.statements.filter(extendedOneOf)
  const initializers = []
  for (const statement of source.statements) {
    if (!ts.isVariableStatement(statement)
      || !statement.modifiers?.some(modifier => modifier.kind === ts.SyntaxKind.ExportKeyword)) continue
    for (const declaration of statement.declarationList.declarations) {
      if (declaration.initializer) initializers.push(declaration.initializer)
    }
  }

  // Each generated oneOf schema can be the first one loaded. Keep its own
  // registration inside the same pure call so neither survives without the other.
  const [registration] = registrations
  if (registration) {
    const args = registration.expression.arguments
    if (registrations.length !== 1 || initializers.length !== 1
      || registration.end > initializers[0].getStart(source)
      || args.length !== 2 || !ts.isArrowFunction(args[1])) {
      throw new Error('Unsupported ExtendedOneOf registration or schema layout')
    }
    const initializer = initializers[0]
    const setup = registration.getText(source).replaceAll('\n', '\n  ')
    return code.slice(0, registration.getStart(source))
      + code.slice(registration.end, initializer.getStart(source)).trimStart()
      + `/* @__PURE__ */ (() => {\n  ${setup}\n  return (${initializer.getText(source)})\n})()`
      + code.slice(initializer.end)
  }

  let result = code
  for (const initializer of initializers.reverse()) {
    const start = initializer.getStart(source)
    result = result.slice(0, start) + '/* @__PURE__ */ (() => ('
      + result.slice(start, initializer.end) + '))()' + result.slice(initializer.end)
  }
  return result
}
