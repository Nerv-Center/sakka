import { resolveCanvas } from '../core/canvas'
import type { CamouflageOptions, EffectInstance } from '../types'

type Scheme = [color1: number[], color2: number[], color3: number[], bg: number[]]

const SCHEMES: Scheme[] = [
  // Indigo + Pink
  [[0.39, 0.4, 0.95], [0.93, 0.28, 0.6], [0.55, 0.36, 0.96], [0.04, 0.04, 0.07]],
  // Green + Cyan
  [[0.13, 0.77, 0.37], [0.02, 0.71, 0.83], [0.06, 0.52, 0.55], [0.03, 0.05, 0.07]],
  // Amber + Red
  [[0.96, 0.62, 0.04], [0.94, 0.27, 0.27], [0.85, 0.45, 0.1], [0.07, 0.04, 0.03]],
  // Purple + Blue
  [[0.55, 0.36, 0.96], [0.23, 0.51, 0.93], [0.4, 0.25, 0.85], [0.04, 0.03, 0.08]],
  // Pink + Gold
  [[0.93, 0.28, 0.6], [0.96, 0.62, 0.04], [0.9, 0.4, 0.35], [0.06, 0.03, 0.05]],
]

const VERT_SRC = `
attribute vec2 pos;
void main() { gl_Position = vec4(pos, 0.0, 1.0); }
`

const FRAG_SRC = `
precision highp float;
uniform float time;
uniform vec2 resolution;
uniform vec3 color1, color2, color3, bgColor;

vec3 mod289(vec3 x) { return x - floor(x * (1.0 / 289.0)) * 289.0; }
vec2 mod289v2(vec2 x) { return x - floor(x * (1.0 / 289.0)) * 289.0; }
vec3 permute(vec3 x) { return mod289(((x*34.0)+1.0)*x); }

float snoise(vec2 v) {
  const vec4 C = vec4(0.211324865405187, 0.366025403784439,
                     -0.577350269189626, 0.024390243902439);
  vec2 i = floor(v + dot(v, C.yy));
  vec2 x0 = v - i + dot(i, C.xx);
  vec2 i1 = (x0.x > x0.y) ? vec2(1.0, 0.0) : vec2(0.0, 1.0);
  vec4 x12 = x0.xyxy + C.xxzz;
  x12.xy -= i1;
  i = mod289v2(i);
  vec3 p = permute(permute(i.y + vec3(0.0, i1.y, 1.0)) + i.x + vec3(0.0, i1.x, 1.0));
  vec3 m = max(0.5 - vec3(dot(x0,x0), dot(x12.xy,x12.xy), dot(x12.zw,x12.zw)), 0.0);
  m = m*m; m = m*m;
  vec3 x = 2.0 * fract(p * C.www) - 1.0;
  vec3 h = abs(x) - 0.5;
  vec3 ox = floor(x + 0.5);
  vec3 a0 = x - ox;
  m *= 1.79284291400159 - 0.85373472095314 * (a0*a0 + h*h);
  vec3 g;
  g.x = a0.x * x0.x + h.x * x0.y;
  g.yz = a0.yz * x12.xz + h.yz * x12.yw;
  return 130.0 * dot(m, g);
}

float lavaBlob(vec2 uv, float t) {
  float n1 = snoise(uv * 1.5 + vec2(t * 0.15, t * 0.1));
  float n2 = snoise(uv * 2.5 + vec2(-t * 0.1, t * 0.18));
  float n3 = snoise(uv * 0.8 + vec2(t * 0.08, -t * 0.12));
  return (n1 + n2 * 0.6 + n3 * 0.3) * 0.5 + 0.5;
}

void main() {
  vec2 uv = gl_FragCoord.xy / resolution;
  uv.x *= resolution.x / resolution.y;
  float t = time;

  float blob1 = lavaBlob(uv + vec2(0.0, -0.2), t);
  float blob2 = lavaBlob(uv * 1.3 + vec2(0.5, 0.3), t * 1.2 + 100.0);
  float blob3 = lavaBlob(uv * 0.7 + vec2(-0.3, 0.1), t * 0.8 + 200.0);

  float b1 = smoothstep(0.48, 0.55, blob1);
  float b2 = smoothstep(0.50, 0.58, blob2);
  float b3 = smoothstep(0.45, 0.54, blob3);

  vec3 col = bgColor;
  col = mix(col, color1 * 0.6, b1 * 0.5);
  col = mix(col, color2 * 0.5, b2 * 0.4);
  col = mix(col, color3 * 0.4, b3 * 0.3);

  float overlap = b1 * b2 + b2 * b3 + b1 * b3;
  col += mix(color1, color2, 0.5) * overlap * 0.15;

  vec2 vig = gl_FragCoord.xy / resolution - 0.5;
  col *= 1.0 - dot(vig, vig) * 0.5;

  gl_FragColor = vec4(col, 1.0);
}
`

function compileShader(gl: WebGLRenderingContext, type: number, src: string): WebGLShader {
  const s = gl.createShader(type)!
  gl.shaderSource(s, src)
  gl.compileShader(s)
  if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) {
    const log = gl.getShaderInfoLog(s)
    gl.deleteShader(s)
    throw new Error(`sakka-effects camouflage: shader compile failed: ${log}`)
  }
  return s
}

function lerp3(a: number[], b: number[], t: number): number[] {
  return [a[0]! + (b[0]! - a[0]!) * t, a[1]! + (b[1]! - a[1]!) * t, a[2]! + (b[2]! - a[2]!) * t]
}

export function createCamouflage(opts: CamouflageOptions): EffectInstance {
  const canvas = resolveCanvas(opts.canvas)
  const gl = canvas.getContext('webgl')
  if (!gl) throw new Error('sakka-effects camouflage: WebGL not available')

  let scheme = opts.scheme ?? 0
  let currentScheme = scheme
  let targetScheme = scheme
  let schemeBlend = 1.0
  let animId = 0
  const startT = performance.now()

  // Compile program
  const vs = compileShader(gl, gl.VERTEX_SHADER, VERT_SRC)
  const fs = compileShader(gl, gl.FRAGMENT_SHADER, FRAG_SRC)
  const prog = gl.createProgram()!
  gl.attachShader(prog, vs)
  gl.attachShader(prog, fs)
  gl.linkProgram(prog)
  if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) {
    throw new Error(`sakka-effects camouflage: program link failed: ${gl.getProgramInfoLog(prog)}`)
  }
  gl.useProgram(prog)

  // Full-screen quad
  const buf = gl.createBuffer()!
  gl.bindBuffer(gl.ARRAY_BUFFER, buf)
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), gl.STATIC_DRAW)
  const posLoc = gl.getAttribLocation(prog, 'pos')
  gl.enableVertexAttribArray(posLoc)
  gl.vertexAttribPointer(posLoc, 2, gl.FLOAT, false, 0, 0)

  // Uniform locations
  const uTime = gl.getUniformLocation(prog, 'time')
  const uRes = gl.getUniformLocation(prog, 'resolution')
  const uCol1 = gl.getUniformLocation(prog, 'color1')
  const uCol2 = gl.getUniformLocation(prog, 'color2')
  const uCol3 = gl.getUniformLocation(prog, 'color3')
  const uBg = gl.getUniformLocation(prog, 'bgColor')

  function resize() {
    canvas.width = window.innerWidth
    canvas.height = window.innerHeight
    gl!.viewport(0, 0, canvas.width, canvas.height)
  }

  function render() {
    const t = (performance.now() - startT) / 1000

    schemeBlend = Math.min(1.0, schemeBlend + 0.015)
    const from = SCHEMES[currentScheme] ?? SCHEMES[0]!
    const to = SCHEMES[targetScheme] ?? SCHEMES[0]!
    const c1 = lerp3(from[0], to[0], schemeBlend)
    const c2 = lerp3(from[1], to[1], schemeBlend)
    const c3 = lerp3(from[2], to[2], schemeBlend)
    const bg = lerp3(from[3], to[3], schemeBlend)

    gl!.uniform1f(uTime, t)
    gl!.uniform2f(uRes, canvas.width, canvas.height)
    gl!.uniform3f(uCol1, c1[0]!, c1[1]!, c1[2]!)
    gl!.uniform3f(uCol2, c2[0]!, c2[1]!, c2[2]!)
    gl!.uniform3f(uCol3, c3[0]!, c3[1]!, c3[2]!)
    gl!.uniform3f(uBg, bg[0]!, bg[1]!, bg[2]!)

    gl!.drawArrays(gl!.TRIANGLE_STRIP, 0, 4)
    animId = requestAnimationFrame(render)
  }

  resize()
  window.addEventListener('resize', resize)

  return {
    start() { render() },
    destroy() {
      cancelAnimationFrame(animId)
      window.removeEventListener('resize', resize)
      gl!.deleteProgram(prog)
      gl!.deleteShader(vs)
      gl!.deleteShader(fs)
      gl!.deleteBuffer(buf)
    },
    update(newOpts) {
      if ('scheme' in newOpts) {
        const s = newOpts.scheme as number
        if (s >= 0 && s < SCHEMES.length && s !== targetScheme) {
          currentScheme = targetScheme
          targetScheme = s
          schemeBlend = 0.0
          scheme = s
        }
      }
    },
    resize,
  }
}
