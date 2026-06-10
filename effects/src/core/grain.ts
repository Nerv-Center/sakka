/** Apply film grain noise to a canvas 2D context */
export function applyGrain(
  ctx: CanvasRenderingContext2D,
  width: number,
  height: number,
  intensity: number,
): void {
  if (intensity <= 0) return
  const imageData = ctx.getImageData(0, 0, width, height)
  const data = imageData.data
  const strength = intensity / 100
  for (let i = 0; i < data.length; i += 4) {
    const noise = (Math.random() - 0.5) * 80 * strength
    data[i]! += noise
    data[i + 1]! += noise
    data[i + 2]! += noise
  }
  ctx.putImageData(imageData, 0, 0)
}

/** GLSL snippet for film grain — include in fragment shaders */
export const GLSL_GRAIN = `
float grainRand(vec2 co) {
  return fract(sin(dot(co, vec2(12.9898, 78.233))) * 43758.5453);
}

vec3 applyGrain(vec3 color, vec2 fragCoord, float time, float strength) {
  float grain = (grainRand(fragCoord + fract(time * 137.0)) - 0.5) * strength * 0.01;
  grain += (grainRand(fragCoord * 1.7 + fract(time * 241.0)) - 0.5) * strength * 0.005;
  return color + grain;
}
`
