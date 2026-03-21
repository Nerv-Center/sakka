/** Draw a radial vignette (darkens edges) */
export function drawVignette(
  ctx: CanvasRenderingContext2D,
  width: number,
  height: number,
  strength = 0.7,
): void {
  const grad = ctx.createRadialGradient(
    width / 2, height / 2, width * 0.2,
    width / 2, height / 2, width * 0.8,
  )
  grad.addColorStop(0, 'rgba(0,0,0,0)')
  grad.addColorStop(1, `rgba(0,0,0,${strength})`)
  ctx.fillStyle = grad
  ctx.fillRect(0, 0, width, height)
}

/** GLSL snippet for vignette */
export const GLSL_VIGNETTE = `
vec3 applyVignette(vec3 color, vec2 uv, float strength) {
  vec2 center = uv - 0.5;
  float dist = length(center);
  return color * (1.0 - dist * dist * strength);
}
`
