import { describe,expect,it } from 'vitest'
import { isProjection } from './projection-validation'
import type { ProjectionNode } from './types'
const range=(from:number,to:number)=>({from,to})
function paragraphLimit() {
 const nodes:ProjectionNode[]=[]
 for(let i=0;i<32768;i++) {
  nodes.push({kind:'editable',range:range(i*32,i*32+30),text:'Hello words and retained text.'})
  nodes.push({kind:'opaque',range:range(i*32+30,(i+1)*32),reason:'unsupported_syntax'})
 }
 return {revision:0,mode:'visual',byteLength:1048576,nodes,diagnostics:[]}
}
describe('projection wire budgets',()=>{
 it('accepts a full one MiB paragraph projection with its CST boundary caret',()=>{
  const projection=paragraphLimit()
  projection.nodes.push({kind:'editable',range:range(1048576,1048576),text:''})
  expect(isProjection(projection)).toBe(true)
 })
 it('allows both document boundary carets without increasing the ordinary node budget',()=>{
  const projection=paragraphLimit()
  projection.nodes.unshift({kind:'editable',range:range(0,0),text:''})
  projection.nodes.push({kind:'editable',range:range(1048576,1048576),text:''})
  expect(isProjection(projection)).toBe(true)
  projection.nodes.splice(projection.nodes.length-1,0,{kind:'opaque',range:range(1048576,1048576),reason:'extra'})
  expect(isProjection(projection)).toBe(false)
 })
})

describe('append-table proof', () => {
  const projection = { revision: 0, mode: 'visual', byteLength: 0, nodes: [{kind:'editable',range:range(0,0),text:''}], diagnostics: [] }
  it.each([null, 1, 0, 'true', {}])('rejects a non-boolean proof %j', proof => {
    expect(isProjection({ ...projection, canAppendTable: proof })).toBe(false)
  })
  it('accepts only a boolean claim from a visual CST', () => {
    expect(isProjection({ ...projection, canAppendTable: true })).toBe(true)
    expect(isProjection({ ...projection, canAppendTable: false })).toBe(true)
    expect(isProjection({ ...projection, mode: 'source', nodes: [], canAppendTable: true })).toBe(false)
    expect(isProjection({ ...projection, mode: 'source', nodes: [], canAppendTable: false })).toBe(true)
  })
})

it('rejects insertion proof outside its current visual source boundary', () => {
  const projection = { revision: 0, mode: 'visual', byteLength: 1, nodes: [{ kind: 'editable', range: range(0, 1), text: 'a' }], diagnostics: [] }
  for (const tableInsertionEnd of [-1, 2, 0.5, null, '1']) expect(isProjection({ ...projection, tableInsertionEnd })).toBe(false)
  expect(isProjection({ ...projection, tableInsertionEnd: 0 })).toBe(true)
  expect(isProjection({ ...projection, tableInsertionEnd: 1 })).toBe(true)
  expect(isProjection({ ...projection, mode: 'source', nodes: [], tableInsertionEnd: 0 })).toBe(false)
})