import { resolveCanvas } from '../core/canvas'
import type { LavaOptions, EffectInstance } from '../types'

type Scheme = [color1: number[], color2: number[], bg: number[]]

const SCHEMES: Scheme[] = [
  [[0.39, 0.4, 0.95], [0.93, 0.28, 0.6], [0.04, 0.04, 0.08]],
  [[0.13, 0.77, 0.37], [0.02, 0.71, 0.83], [0.03, 0.05, 0.06]],
  [[0.96, 0.62, 0.04], [0.94, 0.27, 0.27], [0.06, 0.03, 0.03]],
  [[0.02, 0.71, 0.83], [0.55, 0.36, 0.96], [0.03, 0.03, 0.07]],
]

const VERT_SRC = `attribute vec2 pos; void main(){gl_Position=vec4(pos,0,1);}`

const FRAG_SRC = `
precision highp float;
uniform float time, chromaStr, speed;
uniform vec2 resolution;
uniform vec3 col1, col2, bgCol;

#define NUM_BLOBS 6
#define MAX_STEPS 80
#define MAX_DIST 25.0
#define SURF_DIST 0.005
#define SMOOTH_K 0.7

float smin(float a, float b, float k) {
  float h = clamp(0.5 + 0.5*(b-a)/k, 0.0, 1.0);
  return mix(b, a, h) - k*h*(1.0-h);
}

vec3 blobPos[NUM_BLOBS];
float blobRad[NUM_BLOBS];

void computeBlobs(float t) {
  float sp = speed * 0.04;

  blobPos[0] = vec3(
    sin(t*sp*0.37) * 0.6,
    mod(t*sp*0.10, 5.0) - 2.5,
    cos(t*sp*0.29) * 0.4
  );
  blobRad[0] = 0.55 + 0.08*sin(t*sp*0.5);

  blobPos[1] = vec3(
    0.3 + sin(t*sp*0.45 + 2.0) * 0.5,
    mod(t*sp*0.14 + 1.7, 5.0) - 2.5,
    cos(t*sp*0.35 + 1.0) * 0.35
  );
  blobRad[1] = 0.45 + 0.06*sin(t*sp*0.6 + 1.0);

  blobPos[2] = vec3(
    sin(t*sp*0.55 + 4.0) * 0.7,
    mod(t*sp*0.18 + 3.3, 5.0) - 2.5,
    0.2 + cos(t*sp*0.4 + 2.0) * 0.3
  );
  blobRad[2] = 0.4 + 0.05*sin(t*sp*0.7 + 2.0);

  blobPos[3] = vec3(
    cos(t*sp*0.3 + 6.0) * 0.5,
    2.5 - mod(t*sp*0.08 + 0.5, 5.0),
    sin(t*sp*0.25 + 3.0) * 0.3
  );
  blobRad[3] = 0.5 + 0.07*sin(t*sp*0.45 + 3.0);

  blobPos[4] = vec3(
    -0.2 + sin(t*sp*0.6 + 8.0) * 0.4,
    mod(t*sp*0.2 + 4.5, 5.0) - 2.5,
    cos(t*sp*0.5 + 5.0) * 0.25
  );
  blobRad[4] = 0.35 + 0.04*sin(t*sp*0.8 + 4.0);

  blobPos[5] = vec3(
    sin(t*sp*0.25 + 10.0) * 0.5,
    mod(t*sp*0.12 + 2.8, 5.0) - 2.5,
    -0.3 + cos(t*sp*0.3 + 7.0) * 0.4
  );
  blobRad[5] = 0.42 + 0.06*sin(t*sp*0.55 + 5.0);
}

float sceneSDF(vec3 p) {
  float d = length(p - blobPos[0]) - blobRad[0];
  for (int i = 1; i < NUM_BLOBS; i++) {
    float di = length(p - blobPos[i]) - blobRad[i];
    d = smin(d, di, SMOOTH_K);
  }
  return d;
}

vec3 calcNormal(vec3 p) {
  vec2 e = vec2(0.004, 0.0);
  return normalize(vec3(
    sceneSDF(p+e.xyy) - sceneSDF(p-e.xyy),
    sceneSDF(p+e.yxy) - sceneSDF(p-e.yxy),
    sceneSDF(p+e.yyx) - sceneSDF(p-e.yyx)
  ));
}

float march(vec3 ro, vec3 rd) {
  float t = 0.0;
  for (int i = 0; i < MAX_STEPS; i++) {
    vec3 p = ro + rd * t;
    float d = sceneSDF(p);
    if (d < SURF_DIST) return t;
    if (t > MAX_DIST) break;
    t += d * 0.9;
  }
  return -1.0;
}

float marchShort(vec3 ro, vec3 rd) {
  float t = 0.02;
  for (int i = 0; i < 40; i++) {
    vec3 p = ro + rd * t;
    float d = sceneSDF(p);
    if (d < SURF_DIST) return t;
    if (t > 12.0) break;
    t += d;
  }
  return -1.0;
}

float blobMix(vec3 p) {
  float w = 0.0;
  float total = 0.0;
  for (int i = 0; i < NUM_BLOBS; i++) {
    float di = length(p - blobPos[i]);
    float influence = 1.0 / (di * di + 0.01);
    w += float(i) * influence;
    total += influence;
  }
  return w / total;
}

float softShadow(vec3 p, vec3 l) {
  float t = 0.05;
  float res = 1.0;
  for (int i = 0; i < 24; i++) {
    float d = sceneSDF(p + l * t);
    res = min(res, 6.0 * d / t);
    if (d < 0.001) return 0.1;
    t += d;
    if (t > 8.0) break;
  }
  return clamp(res, 0.1, 1.0);
}

float ao(vec3 p, vec3 n) {
  float occ = 0.0;
  float w = 1.0;
  for (int i = 1; i <= 4; i++) {
    float dist = float(i) * 0.08;
    occ += w * (dist - sceneSDF(p + n * dist));
    w *= 0.6;
  }
  return clamp(1.0 - occ * 3.0, 0.0, 1.0);
}

vec3 shade(vec3 p, vec3 rd, vec3 n, float t_hit) {
  vec3 v = -rd;
  vec3 lightPos = vec3(2.0, 3.5, 5.0);
  vec3 lightPos2 = vec3(-1.5, -2.0, 4.0);
  vec3 l1 = normalize(lightPos - p);
  vec3 l2 = normalize(lightPos2 - p);
  vec3 h1 = normalize(l1 + v);
  vec3 h2 = normalize(l2 + v);

  float mf = blobMix(p);
  float colorT = fract(mf / float(NUM_BLOBS - 1) + sin(time * speed * 0.025) * 0.1);
  vec3 baseCol = mix(col1, col2, colorT);
  baseCol = pow(baseCol, vec3(0.9));

  float diff1 = max(dot(n, l1), 0.0);
  float diff2 = max(dot(n, l2), 0.0);
  float spec1 = pow(max(dot(n, h1), 0.0), 64.0);
  float spec2 = pow(max(dot(n, h2), 0.0), 48.0);
  float fres = pow(1.0 - max(dot(n, v), 0.0), 4.0);

  float sss1 = pow(clamp(dot(v, -l1 + n * 0.6), 0.0, 1.0), 2.0);
  float sss2 = pow(clamp(dot(v, -l2 + n * 0.4), 0.0, 1.0), 2.0);
  float sssTotal = (sss1 + sss2 * 0.6) * 0.45;
  vec3 sssCol = baseCol * 1.2 * sssTotal;

  float shadow = softShadow(p + n * 0.02, l1);
  float occ = ao(p, n);

  vec3 ambient = baseCol * 0.08 * occ;
  vec3 diffuse = baseCol * (diff1 * 0.55 * shadow + diff2 * 0.25);
  vec3 specular = vec3(1.0, 0.97, 0.92) * (spec1 * 0.7 * shadow + spec2 * 0.25);
  vec3 rim = mix(col1, col2, 0.5) * fres * 0.3;

  vec3 color = ambient + diffuse + specular + rim + sssCol;

  vec3 refracted = refract(rd, n, 1.0 / 1.3);
  if (length(refracted) > 0.0) {
    float thickness = 0.0;
    vec3 rp = p - n * 0.03;
    for (int i = 0; i < 20; i++) {
      float d = -sceneSDF(rp);
      thickness += 0.05;
      rp += refracted * 0.05;
      if (d > SURF_DIST) break;
    }
    vec3 absorption = exp(-baseCol * thickness * 1.5);
    float behindHit = marchShort(rp, refracted);
    vec3 behindColor = bgCol;
    if (behindHit > 0.0) {
      vec3 bp = rp + refracted * behindHit;
      vec3 bn = calcNormal(bp);
      float bMix = blobMix(bp);
      vec3 bCol = mix(col1, col2, fract(bMix / float(NUM_BLOBS - 1)));
      float bDiff = max(dot(bn, l1), 0.0);
      behindColor = bCol * (0.15 + bDiff * 0.5);
    }
    vec3 interior = behindColor * absorption;
    color = mix(color, color + interior * 0.3, (1.0 - fres) * 0.35);
  }

  vec3 refl = reflect(rd, n);
  float reflHit = marchShort(p + n * 0.03, refl);
  if (reflHit > 0.0) {
    vec3 rp2 = p + n * 0.03 + refl * reflHit;
    vec3 rn = calcNormal(rp2);
    float rMix = blobMix(rp2);
    vec3 rCol = mix(col1, col2, fract(rMix / float(NUM_BLOBS - 1)));
    float rDiff = max(dot(rn, l1), 0.0);
    vec3 reflColor = rCol * (0.1 + rDiff * 0.4);
    color += reflColor * fres * 0.2;
  }

  float fog = 1.0 - smoothstep(2.5, MAX_DIST * 0.5, t_hit);
  color = mix(bgCol, color, fog);

  return color;
}

void main() {
  vec2 uv = (gl_FragCoord.xy - resolution * 0.5) / resolution.y;
  float t = time;
  computeBlobs(t);

  vec3 ro = vec3(0.0, 0.0, 4.5);
  vec3 rd = normalize(vec3(uv, -1.5));

  float hit = march(ro, rd);
  vec3 color = bgCol;

  if (hit > 0.0) {
    vec3 p = ro + rd * hit;
    vec3 n = calcNormal(p);
    color = shade(p, rd, n, hit);
  }

  vec2 center = gl_FragCoord.xy / resolution - 0.5;
  float dist = length(center);
  float ca = chromaStr * 0.005 * dist * dist;
  color.r *= 1.0 + ca;
  color.b *= 1.0 - ca;

  color *= 1.0 - dist * dist * 0.45;

  float grain = (fract(sin(dot(gl_FragCoord.xy, vec2(12.9898,78.233))) * 43758.5453) - 0.5) * 0.015;
  color += grain;

  color = color / (color + 0.8);
  color = pow(color, vec3(0.9));

  gl_FragColor = vec4(color, 1.0);
}
`

function compileShader(gl: WebGLRenderingContext, type: number, src: string): WebGLShader {
  const s = gl.createShader(type)!
  gl.shaderSource(s, src)
  gl.compileShader(s)
  if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) {
    const log = gl.getShaderInfoLog(s)
    gl.deleteShader(s)
    throw new Error(`sakka-effects lava: shader compile failed: ${log}`)
  }
  return s
}

function lerp3(a: number[], b: number[], t: number): number[] {
  return [a[0]! + (b[0]! - a[0]!) * t, a[1]! + (b[1]! - a[1]!) * t, a[2]! + (b[2]! - a[2]!) * t]
}

/** Parse '#rrggbb' hex to [r, g, b] floats (0–1). */
function hexToGl(hex: string): number[] {
  const h = hex.replace('#', '')
  const r = parseInt(h.slice(0, 2), 16) / 255
  const g = parseInt(h.slice(2, 4), 16) / 255
  const b = parseInt(h.slice(4, 6), 16) / 255
  return [r, g, b]
}

export function createLava(opts: LavaOptions): EffectInstance {
  const canvas = resolveCanvas(opts.canvas)
  const gl = canvas.getContext('webgl')
  if (!gl) {
    // WebGL unavailable (e.g. preview iframe) — return a no-op instance
    console.warn('sakka-effects lava: WebGL not available, effect disabled')
    return {
      start() {},
      destroy() {},
      update() {},
      resize() {},
    }
  }

  let chroma = opts.chroma ?? 3
  let speed = opts.speed ?? 6
  let currentScheme = opts.scheme ?? 0
  let targetScheme = currentScheme
  let schemeBlend = 1.0
  let customColors: Scheme | null = (opts.scheme === -1 && opts.customColor1 && opts.customColor2 && opts.customBg)
    ? [hexToGl(opts.customColor1), hexToGl(opts.customColor2), hexToGl(opts.customBg)]
    : null
  let animId = 0
  const startT = performance.now()

  const vs = compileShader(gl, gl.VERTEX_SHADER, VERT_SRC)
  const fs = compileShader(gl, gl.FRAGMENT_SHADER, FRAG_SRC)
  const prog = gl.createProgram()!
  gl.attachShader(prog, vs)
  gl.attachShader(prog, fs)
  gl.linkProgram(prog)
  if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) {
    throw new Error(`sakka-effects lava: program link failed: ${gl.getProgramInfoLog(prog)}`)
  }
  gl.useProgram(prog)

  const buf = gl.createBuffer()!
  gl.bindBuffer(gl.ARRAY_BUFFER, buf)
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), gl.STATIC_DRAW)
  const posLoc = gl.getAttribLocation(prog, 'pos')
  gl.enableVertexAttribArray(posLoc)
  gl.vertexAttribPointer(posLoc, 2, gl.FLOAT, false, 0, 0)

  const uTime = gl.getUniformLocation(prog, 'time')
  const uRes = gl.getUniformLocation(prog, 'resolution')
  const uCol1 = gl.getUniformLocation(prog, 'col1')
  const uCol2 = gl.getUniformLocation(prog, 'col2')
  const uBg = gl.getUniformLocation(prog, 'bgCol')
  const uChroma = gl.getUniformLocation(prog, 'chromaStr')
  const uSpeed = gl.getUniformLocation(prog, 'speed')

  function resize() {
    const maxDpr = opts.maxDpr ?? 1.5
    const dpr = Math.min(window.devicePixelRatio || 1, maxDpr)
    canvas.width = Math.floor(window.innerWidth * dpr)
    canvas.height = Math.floor(window.innerHeight * dpr)
    canvas.style.width = '100%'
    canvas.style.height = '100%'
    gl!.viewport(0, 0, canvas.width, canvas.height)
  }

  function render() {
    const t = (performance.now() - startT) / 1000
    let c1: number[], c2: number[], bg: number[]
    if (customColors) {
      c1 = customColors[0]
      c2 = customColors[1]
      bg = customColors[2]
    } else {
      schemeBlend = Math.min(1, schemeBlend + 0.012)
      const from = SCHEMES[currentScheme] ?? SCHEMES[0]!
      const to = SCHEMES[targetScheme] ?? SCHEMES[0]!
      c1 = lerp3(from[0], to[0], schemeBlend)
      c2 = lerp3(from[1], to[1], schemeBlend)
      bg = lerp3(from[2], to[2], schemeBlend)
    }

    gl!.uniform1f(uTime, t)
    gl!.uniform2f(uRes, canvas.width, canvas.height)
    gl!.uniform3f(uCol1, c1[0]!, c1[1]!, c1[2]!)
    gl!.uniform3f(uCol2, c2[0]!, c2[1]!, c2[2]!)
    gl!.uniform3f(uBg, bg[0]!, bg[1]!, bg[2]!)
    gl!.uniform1f(uChroma, chroma)
    gl!.uniform1f(uSpeed, speed)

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
      if ('chroma' in newOpts) chroma = newOpts.chroma as number
      if ('speed' in newOpts) speed = newOpts.speed as number
      if ('scheme' in newOpts) {
        const s = newOpts.scheme as number
        if (s === -1) {
          // Switch to custom colors
          const c1 = newOpts.customColor1 as string | undefined
          const c2 = newOpts.customColor2 as string | undefined
          const cbg = newOpts.customBg as string | undefined
          if (c1 && c2 && cbg) {
            customColors = [hexToGl(c1), hexToGl(c2), hexToGl(cbg)]
          }
        } else if (s >= 0 && s < SCHEMES.length) {
          customColors = null
          if (s !== targetScheme) {
            currentScheme = targetScheme
            targetScheme = s
            schemeBlend = 0.0
          }
        }
      }
      // Live-update custom colors without scheme change
      if (customColors) {
        if ('customColor1' in newOpts) customColors[0] = hexToGl(newOpts.customColor1 as string)
        if ('customColor2' in newOpts) customColors[1] = hexToGl(newOpts.customColor2 as string)
        if ('customBg' in newOpts) customColors[2] = hexToGl(newOpts.customBg as string)
      }
    },
    resize,
  }
}
