import { resolveCanvas } from '../core/canvas'
import { drawVignette } from '../core/vignette'
import { applyGrain } from '../core/grain'
import type { GrainOptions, EffectInstance } from '../types'

type GrainMode = GrainOptions['mode']

interface Splash {
  x: number
  y: number
  birth: number
  size: number
}

interface FallingDrop {
  x: number
  y: number
  vy: number
  size: number
  birth: number
}

export function createGrain(opts: GrainOptions): EffectInstance {
  const canvas = resolveCanvas(opts.canvas)
  const ctx = canvas.getContext('2d')!

  let W = 0, H = 0
  let animId = 0
  let grainIntensity = opts.grain ?? 40
  let mode: GrainMode = opts.mode ?? 'still-life'
  let startTime = performance.now() / 1000

  // Video mode state
  let videoEl: HTMLVideoElement | null = null
  let videoContrast = opts.videoContrast ?? 100
  let videoBrightness = opts.videoBrightness ?? 0
  let videoInvert = opts.videoInvert ?? false

  // Water drops state
  let splashes: Splash[] = []
  let fallingDrops: FallingDrop[] = []
  let lastSplashSpawn = 0

  function resize() {
    W = window.innerWidth
    H = window.innerHeight
    canvas.width = W
    canvas.height = H
    startTime = performance.now() / 1000
  }

  // === Still Life ===
  function drawStillLife() {
    const floorY = H * 0.65
    ctx.fillStyle = '#0a0a0a'
    ctx.fillRect(0, 0, W, H)

    const floorGrad = ctx.createLinearGradient(0, floorY, 0, H)
    floorGrad.addColorStop(0, '#1a1a1a')
    floorGrad.addColorStop(1, '#0a0a0a')
    ctx.fillStyle = floorGrad
    ctx.fillRect(0, floorY, W, H - floorY)

    const lightGrad = ctx.createRadialGradient(W * 0.8, floorY - 50, 10, W * 0.8, floorY, W * 0.6)
    lightGrad.addColorStop(0, 'rgba(200,200,200,0.15)')
    lightGrad.addColorStop(1, 'rgba(0,0,0,0)')
    ctx.fillStyle = lightGrad
    ctx.fillRect(0, 0, W, H)

    // Sphere
    const sx = W * 0.3, sy = floorY - 60, sr = 55
    const sphereGrad = ctx.createRadialGradient(sx - 15, sy - 20, 5, sx, sy, sr)
    sphereGrad.addColorStop(0, '#888')
    sphereGrad.addColorStop(0.7, '#333')
    sphereGrad.addColorStop(1, '#111')
    ctx.fillStyle = sphereGrad
    ctx.beginPath()
    ctx.arc(sx, sy, sr, 0, Math.PI * 2)
    ctx.fill()

    // Cube
    const cxx = W * 0.55, cyy = floorY - 40
    ctx.fillStyle = '#2a2a2a'
    ctx.fillRect(cxx, cyy - 50, 60, 50)
    ctx.fillStyle = '#1a1a1a'
    ctx.beginPath()
    ctx.moveTo(cxx + 60, cyy - 50)
    ctx.lineTo(cxx + 80, cyy - 65)
    ctx.lineTo(cxx + 80, cyy - 15)
    ctx.lineTo(cxx + 60, cyy)
    ctx.fill()
    ctx.fillStyle = '#333'
    ctx.beginPath()
    ctx.moveTo(cxx, cyy - 50)
    ctx.lineTo(cxx + 20, cyy - 65)
    ctx.lineTo(cxx + 80, cyy - 65)
    ctx.lineTo(cxx + 60, cyy - 50)
    ctx.fill()

    // Cylinder
    const clx = W * 0.75, cly = floorY
    const clGrad = ctx.createLinearGradient(clx - 25, 0, clx + 25, 0)
    clGrad.addColorStop(0, '#222')
    clGrad.addColorStop(0.4, '#555')
    clGrad.addColorStop(0.6, '#444')
    clGrad.addColorStop(1, '#111')
    ctx.fillStyle = clGrad
    ctx.fillRect(clx - 25, cly - 80, 50, 80)
    ctx.fillStyle = '#444'
    ctx.beginPath()
    ctx.ellipse(clx, cly - 80, 25, 8, 0, 0, Math.PI * 2)
    ctx.fill()

    // Shadow
    ctx.fillStyle = 'rgba(0,0,0,0.3)'
    ctx.beginPath()
    ctx.ellipse(sx, floorY + 5, sr * 1.2, 8, 0, 0, Math.PI * 2)
    ctx.fill()

    drawVignette(ctx, W, H, 0.7)
  }

  // === Darkroom ===
  function drawDarkroom(t: number) {
    const elapsed = t - startTime
    ctx.fillStyle = '#0a0000'
    ctx.fillRect(0, 0, W, H)

    const redGrad = ctx.createRadialGradient(W * 0.3, 0, 10, W * 0.3, H * 0.3, H * 0.5)
    redGrad.addColorStop(0, 'rgba(80,0,0,0.3)')
    redGrad.addColorStop(1, 'rgba(0,0,0,0)')
    ctx.fillStyle = redGrad
    ctx.fillRect(0, 0, W, H)

    const reveal = Math.min(1, elapsed / 8)

    ctx.fillStyle = `rgba(30,25,20,${reveal * 0.3})`
    ctx.fillRect(W * 0.1, H * 0.1, W * 0.8, H * 0.8)

    const trayY = H * 0.85
    ctx.fillStyle = `rgba(40,5,5,${reveal * 0.4})`
    ctx.fillRect(W * 0.15, trayY, W * 0.7, H * 0.1)
    for (let i = 0; i < 20; i++) {
      const lx = W * 0.15 + Math.sin(t * 0.5 + i * 0.7) * W * 0.35 + W * 0.35
      const ly = trayY + Math.sin(t * 0.3 + i * 1.1) * 5 + H * 0.05
      ctx.fillStyle = `rgba(80,10,10,${reveal * 0.15})`
      ctx.fillRect(lx, ly, 30 + Math.sin(i) * 15, 1)
    }

    ctx.strokeStyle = `rgba(100,100,100,${reveal * 0.3})`
    ctx.lineWidth = 3
    ctx.beginPath()
    ctx.moveTo(W * 0.6, trayY - 20)
    ctx.quadraticCurveTo(W * 0.62, trayY, W * 0.58, trayY + 15)
    ctx.stroke()
    ctx.beginPath()
    ctx.moveTo(W * 0.61, trayY - 20)
    ctx.quadraticCurveTo(W * 0.63, trayY, W * 0.65, trayY + 15)
    ctx.stroke()

    drawVignette(ctx, W, H, 0.85)
  }

  // === Spotlight ===
  function drawSpotlight(t: number) {
    ctx.fillStyle = '#000'
    ctx.fillRect(0, 0, W, H)

    const cardCx = W / 2
    const cardCy = H / 2
    const cardW = 420
    const cardH = 500

    const spotGrad = ctx.createRadialGradient(cardCx, cardCy - 200, 10, cardCx, cardCy, cardH * 0.8)
    spotGrad.addColorStop(0, 'rgba(220,220,210,0.25)')
    spotGrad.addColorStop(0.5, 'rgba(150,150,140,0.08)')
    spotGrad.addColorStop(1, 'rgba(0,0,0,0)')
    ctx.fillStyle = spotGrad
    ctx.fillRect(0, 0, W, H)

    ctx.strokeStyle = 'rgba(255,255,255,0.015)'
    ctx.lineWidth = 2
    for (let i = -3; i <= 3; i++) {
      ctx.beginPath()
      ctx.moveTo(cardCx + i * 5, 0)
      ctx.lineTo(cardCx + i * cardW * 0.4, cardCy + cardH * 0.5)
      ctx.stroke()
    }

    ctx.fillStyle = 'rgba(255,255,255,0.3)'
    for (let i = 0; i < 40; i++) {
      const seed = i * 127.1 + 311.7
      const px = cardCx + Math.sin(seed + t * 0.1) * cardW * 0.5
      const py = Math.sin(seed * 1.3 + t * 0.15) * H * 0.4 + cardCy * 0.5
      const dist = Math.abs(px - cardCx) / (cardW * 0.5)
      if (dist > 1) continue
      const brightness = (1 - dist) * 0.4
      const size = 0.5 + Math.sin(seed + t * 0.3) * 0.3
      ctx.globalAlpha = brightness
      ctx.beginPath()
      ctx.arc(px, py, size, 0, Math.PI * 2)
      ctx.fill()
    }
    ctx.globalAlpha = 1

    const floorGrad = ctx.createLinearGradient(0, H * 0.75, 0, H)
    floorGrad.addColorStop(0, 'rgba(40,40,38,0.15)')
    floorGrad.addColorStop(1, 'rgba(0,0,0,0)')
    ctx.fillStyle = floorGrad
    ctx.fillRect(cardCx - cardW * 0.6, H * 0.75, cardW * 1.2, H * 0.25)

    drawVignette(ctx, W, H, 0.9)
  }

  // === Typography ===
  function drawTypography(t: number) {
    ctx.fillStyle = '#0a0a0a'
    ctx.fillRect(0, 0, W, H)

    ctx.fillStyle = 'rgba(255,255,255,0.04)'
    ctx.font = `bold ${H * 0.35}px sans-serif`
    ctx.textAlign = 'center'
    ctx.textBaseline = 'middle'

    const words = ['SAKKA', 'BLOG']
    words.forEach((word, i) => {
      const y = H * 0.35 + i * H * 0.32
      ctx.fillText(word, W / 2 + Math.sin(t * 0.1 + i) * 3, y)
    })

    ctx.font = `bold ${H * 0.06}px sans-serif`
    ctx.fillStyle = 'rgba(255,255,255,0.02)'
    for (let row = 0; row < 15; row++) {
      const y = row * H * 0.08 + 20
      ctx.fillText('INVITATION \u00b7 WELCOME \u00b7 JOIN US \u00b7 ', W / 2, y)
    }

    drawVignette(ctx, W, H, 0.6)
  }

  // === Topographic ===
  function drawTopographicMode(t: number) {
    ctx.fillStyle = '#0a0a0a'
    ctx.fillRect(0, 0, W, H)

    const topCx = W * 0.5 + Math.sin(t * 0.1) * 30
    const topCy = H * 0.5 + Math.cos(t * 0.08) * 20

    for (let ring = 1; ring < 25; ring++) {
      const radius = ring * 35
      ctx.strokeStyle = `rgba(255,255,255,${0.06 - ring * 0.002})`
      ctx.lineWidth = 1
      ctx.beginPath()
      for (let a = 0; a <= Math.PI * 2; a += 0.05) {
        const wobble = Math.sin(a * 3 + ring * 0.5 + t * 0.2) * 15
                     + Math.sin(a * 7 + ring * 0.3) * 8
        const r = radius + wobble
        const px = topCx + Math.cos(a) * r
        const py = topCy + Math.sin(a) * r * 0.7
        if (a === 0) ctx.moveTo(px, py)
        else ctx.lineTo(px, py)
      }
      ctx.closePath()
      ctx.stroke()
    }

    ctx.fillStyle = 'rgba(255,255,255,0.04)'
    ctx.font = '10px sans-serif'
    ctx.textAlign = 'left'
    for (let ring = 3; ring < 20; ring += 4) {
      const r = ring * 35
      ctx.fillText(`${ring * 100}m`, topCx + r * 0.7, topCy - r * 0.3)
    }

    drawVignette(ctx, W, H, 0.7)
  }

  // === Moon ===
  function drawMoon(t: number) {
    ctx.fillStyle = '#000'
    ctx.fillRect(0, 0, W, H)

    const horizonY = H * 0.6

    const surfGrad = ctx.createLinearGradient(0, horizonY, W, H)
    surfGrad.addColorStop(0, '#3a3a3a')
    surfGrad.addColorStop(0.5, '#1a1a1a')
    surfGrad.addColorStop(1, '#0a0a0a')
    ctx.fillStyle = surfGrad
    ctx.fillRect(0, horizonY, W, H - horizonY)

    const craters = [
      { x: W * 0.15, y: horizonY + 60, r: 45 },
      { x: W * 0.4, y: horizonY + 100, r: 30 },
      { x: W * 0.65, y: horizonY + 40, r: 55 },
      { x: W * 0.85, y: horizonY + 80, r: 25 },
      { x: W * 0.25, y: horizonY + 150, r: 35 },
      { x: W * 0.7, y: horizonY + 130, r: 40 },
      { x: W * 0.5, y: horizonY + 170, r: 20 },
    ]

    for (const c of craters) {
      const crGrad = ctx.createRadialGradient(c.x - c.r * 0.3, c.y - c.r * 0.2, c.r * 0.1, c.x, c.y, c.r)
      crGrad.addColorStop(0, 'rgba(60,60,60,0.4)')
      crGrad.addColorStop(0.6, 'rgba(10,10,10,0.5)')
      crGrad.addColorStop(1, 'rgba(0,0,0,0)')
      ctx.fillStyle = crGrad
      ctx.beginPath()
      ctx.ellipse(c.x, c.y, c.r, c.r * 0.5, 0, 0, Math.PI * 2)
      ctx.fill()

      ctx.strokeStyle = 'rgba(80,80,80,0.2)'
      ctx.lineWidth = 1
      ctx.beginPath()
      ctx.ellipse(c.x, c.y, c.r, c.r * 0.5, 0, Math.PI * 0.8, Math.PI * 1.8)
      ctx.stroke()
    }

    // Stars
    for (let i = 0; i < 60; i++) {
      const seed = i * 73.1 + 17.3
      const starX = (Math.sin(seed) * 0.5 + 0.5) * W
      const starY = (Math.sin(seed * 1.7 + 3.1) * 0.5 + 0.5) * horizonY
      const brightness = 0.2 + Math.sin(t * 0.5 + seed) * 0.15
      const size = 0.5 + Math.sin(seed * 2.3) * 0.3
      ctx.fillStyle = `rgba(255,255,255,${brightness})`
      ctx.beginPath()
      ctx.arc(starX, starY, size, 0, Math.PI * 2)
      ctx.fill()
    }

    // Earth
    const earthGrad = ctx.createRadialGradient(W * 0.8, horizonY * 0.3, 5, W * 0.8, horizonY * 0.3, 25)
    earthGrad.addColorStop(0, 'rgba(150,150,160,0.3)')
    earthGrad.addColorStop(0.8, 'rgba(80,80,90,0.15)')
    earthGrad.addColorStop(1, 'rgba(0,0,0,0)')
    ctx.fillStyle = earthGrad
    ctx.beginPath()
    ctx.arc(W * 0.8, horizonY * 0.3, 25, 0, Math.PI * 2)
    ctx.fill()

    drawVignette(ctx, W, H, 0.8)
  }

  // === Video ===
  function drawVideo() {
    if (!videoEl) {
      ctx.fillStyle = '#0a0a0a'
      ctx.fillRect(0, 0, W, H)
      drawVignette(ctx, W, H, 0.6)
      return
    }
    if (videoEl.paused) videoEl.play()
    if (videoEl.readyState >= 2) {
      const vw = videoEl.videoWidth, vh = videoEl.videoHeight
      const scale = Math.max(W / vw, H / vh)
      const dw = vw * scale, dh = vh * scale
      const dx = (W - dw) / 2, dy = (H - dh) / 2
      ctx.drawImage(videoEl, dx, dy, dw, dh)

      const contrast = videoContrast / 100
      const imageData = ctx.getImageData(0, 0, W, H)
      const data = imageData.data
      for (let i = 0; i < data.length; i += 4) {
        let gray = data[i] * 0.299 + data[i + 1] * 0.587 + data[i + 2] * 0.114
        gray = ((gray - 128) * contrast) + 128
        gray += videoBrightness
        if (videoInvert) gray = 255 - gray
        gray = Math.max(0, Math.min(255, gray))
        data[i] = gray
        data[i + 1] = gray
        data[i + 2] = gray
      }
      ctx.putImageData(imageData, 0, 0)
    } else {
      ctx.fillStyle = '#0a0a0a'
      ctx.fillRect(0, 0, W, H)
    }
    drawVignette(ctx, W, H, 0.6)
  }

  // === Void ===
  function drawVoid(t: number) {
    ctx.fillStyle = '#000'
    ctx.fillRect(0, 0, W, H)

    const horizonY = H * 0.45
    const vpX = W * 0.5

    for (let i = 1; i < 40; i++) {
      const depth = i / 40
      const y = horizonY + (H - horizonY) * (1 - 1 / (1 + depth * 4))
      const brightness = Math.max(0, 0.06 * (1 - depth * 0.8))
      ctx.strokeStyle = `rgba(255,255,255,${brightness})`
      ctx.lineWidth = 0.5
      ctx.beginPath()
      ctx.moveTo(0, y)
      ctx.lineTo(W, y)
      ctx.stroke()
    }

    for (let i = -15; i <= 15; i++) {
      const spread = i * 80
      const brightness = Math.max(0, 0.04 * (1 - Math.abs(i) * 0.05))
      ctx.strokeStyle = `rgba(255,255,255,${brightness})`
      ctx.lineWidth = 0.5
      ctx.beginPath()
      ctx.moveTo(vpX, horizonY)
      ctx.lineTo(vpX + spread, H)
      ctx.stroke()
    }

    const lightGrad = ctx.createRadialGradient(vpX, H * 0.7, 5, vpX, H * 0.7, H * 0.4)
    lightGrad.addColorStop(0, 'rgba(180,170,150,0.08)')
    lightGrad.addColorStop(1, 'rgba(0,0,0,0)')
    ctx.fillStyle = lightGrad
    ctx.fillRect(0, horizonY, W, H - horizonY)

    const distX = vpX + Math.sin(t * 0.05) * 5
    const distY = horizonY + 15
    const distGrad = ctx.createRadialGradient(distX, distY, 0, distX, distY, 12)
    distGrad.addColorStop(0, 'rgba(100,95,85,0.06)')
    distGrad.addColorStop(0.5, 'rgba(60,55,50,0.03)')
    distGrad.addColorStop(1, 'rgba(0,0,0,0)')
    ctx.fillStyle = distGrad
    ctx.beginPath()
    ctx.arc(distX, distY, 12, 0, Math.PI * 2)
    ctx.fill()

    const horizGrad = ctx.createLinearGradient(0, horizonY - 30, 0, horizonY + 30)
    horizGrad.addColorStop(0, 'rgba(0,0,0,0)')
    horizGrad.addColorStop(0.5, 'rgba(30,28,25,0.08)')
    horizGrad.addColorStop(1, 'rgba(0,0,0,0)')
    ctx.fillStyle = horizGrad
    ctx.fillRect(0, horizonY - 30, W, 60)

    drawVignette(ctx, W, H, 0.9)
  }

  // === Corridor ===
  function drawCorridor(t: number) {
    ctx.fillStyle = '#000'
    ctx.fillRect(0, 0, W, H)

    const vpX = W * 0.5
    const vpY = H * 0.48

    // Floor
    const floorGrad = ctx.createLinearGradient(0, H, 0, vpY)
    floorGrad.addColorStop(0, 'rgba(40,38,35,0.6)')
    floorGrad.addColorStop(1, 'rgba(5,5,5,0)')
    ctx.fillStyle = floorGrad
    ctx.beginPath()
    ctx.moveTo(0, H)
    ctx.lineTo(vpX - 120, vpY + 20)
    ctx.lineTo(vpX + 120, vpY + 20)
    ctx.lineTo(W, H)
    ctx.fill()

    // Ceiling
    const ceilGrad = ctx.createLinearGradient(0, 0, 0, vpY)
    ceilGrad.addColorStop(0, 'rgba(25,23,20,0.4)')
    ceilGrad.addColorStop(1, 'rgba(5,5,5,0)')
    ctx.fillStyle = ceilGrad
    ctx.beginPath()
    ctx.moveTo(0, 0)
    ctx.lineTo(vpX - 120, vpY - 20)
    ctx.lineTo(vpX + 120, vpY - 20)
    ctx.lineTo(W, 0)
    ctx.fill()

    // Left wall
    const lwGrad = ctx.createLinearGradient(0, 0, vpX - 120, 0)
    lwGrad.addColorStop(0, 'rgba(35,32,28,0.5)')
    lwGrad.addColorStop(1, 'rgba(5,5,5,0)')
    ctx.fillStyle = lwGrad
    ctx.beginPath()
    ctx.moveTo(0, 0)
    ctx.lineTo(vpX - 120, vpY - 20)
    ctx.lineTo(vpX - 120, vpY + 20)
    ctx.lineTo(0, H)
    ctx.fill()

    // Right wall
    const rwGrad = ctx.createLinearGradient(W, 0, vpX + 120, 0)
    rwGrad.addColorStop(0, 'rgba(30,28,25,0.4)')
    rwGrad.addColorStop(1, 'rgba(5,5,5,0)')
    ctx.fillStyle = rwGrad
    ctx.beginPath()
    ctx.moveTo(W, 0)
    ctx.lineTo(vpX + 120, vpY - 20)
    ctx.lineTo(vpX + 120, vpY + 20)
    ctx.lineTo(W, H)
    ctx.fill()

    // Wall edges
    ctx.strokeStyle = 'rgba(255,255,255,0.03)'
    ctx.lineWidth = 1
    ctx.beginPath(); ctx.moveTo(0, 0); ctx.lineTo(vpX - 120, vpY - 20); ctx.stroke()
    ctx.beginPath(); ctx.moveTo(0, H); ctx.lineTo(vpX - 120, vpY + 20); ctx.stroke()
    ctx.beginPath(); ctx.moveTo(W, 0); ctx.lineTo(vpX + 120, vpY - 20); ctx.stroke()
    ctx.beginPath(); ctx.moveTo(W, H); ctx.lineTo(vpX + 120, vpY + 20); ctx.stroke()

    // Overhead lights
    for (let i = 0; i < 6; i++) {
      const depth = (i + 1) / 7
      const perspective = 1 / (1 + depth * 3)
      const ly = vpY + (H - vpY) * (1 - perspective) * 0.9
      const lx = vpX
      const spread = 80 * (1 - depth * 0.6)
      const brightness = 0.04 * (1 - depth * 0.7)

      const fixY = vpY - vpY * (1 - perspective) * 0.5
      ctx.fillStyle = `rgba(200,190,170,${brightness * 2})`
      ctx.fillRect(lx - 3 * perspective, fixY, 6 * perspective, 2)

      const poolGrad = ctx.createRadialGradient(lx, ly, 0, lx, ly, spread)
      poolGrad.addColorStop(0, `rgba(180,170,150,${brightness})`)
      poolGrad.addColorStop(1, 'rgba(0,0,0,0)')
      ctx.fillStyle = poolGrad
      ctx.beginPath()
      ctx.ellipse(lx, ly, spread, spread * 0.3, 0, 0, Math.PI * 2)
      ctx.fill()

      if (Math.sin(t * 3 + i * 2.7) > 0.95) {
        const flickGrad = ctx.createRadialGradient(lx, ly, 0, lx, ly, spread * 0.5)
        flickGrad.addColorStop(0, `rgba(200,190,170,${brightness * 3})`)
        flickGrad.addColorStop(1, 'rgba(0,0,0,0)')
        ctx.fillStyle = flickGrad
        ctx.beginPath()
        ctx.ellipse(lx, ly, spread * 0.5, spread * 0.15, 0, 0, Math.PI * 2)
        ctx.fill()
      }
    }

    // Doors
    for (let i = 0; i < 4; i++) {
      const depth = (i + 1) / 5
      const perspective = 1 / (1 + depth * 3)
      const dy = vpY + (H * 0.5 - vpY) * (1 - perspective)
      const doorH = 80 * perspective
      const doorW = 25 * perspective

      const lDoorX = (vpX - 120) * perspective + vpX * (1 - perspective) - doorW
      ctx.fillStyle = `rgba(0,0,0,${0.3 * (1 - depth)})`
      ctx.fillRect(lDoorX, dy - doorH * 0.7, doorW, doorH)
      ctx.strokeStyle = `rgba(255,255,255,${0.02 * (1 - depth)})`
      ctx.lineWidth = 0.5
      ctx.strokeRect(lDoorX, dy - doorH * 0.7, doorW, doorH)

      const rDoorX = W - (W - vpX - 120) * perspective - vpX * (1 - perspective)
      ctx.fillStyle = `rgba(0,0,0,${0.3 * (1 - depth)})`
      ctx.fillRect(rDoorX, dy - doorH * 0.7, doorW, doorH)
      ctx.strokeStyle = `rgba(255,255,255,${0.02 * (1 - depth)})`
      ctx.strokeRect(rDoorX, dy - doorH * 0.7, doorW, doorH)
    }

    // End of corridor
    const endGrad = ctx.createRadialGradient(vpX, vpY, 0, vpX, vpY, 40)
    endGrad.addColorStop(0, 'rgba(15,14,12,0.3)')
    endGrad.addColorStop(1, 'rgba(0,0,0,0)')
    ctx.fillStyle = endGrad
    ctx.fillRect(vpX - 40, vpY - 20, 80, 40)

    drawVignette(ctx, W, H, 0.85)
  }

  // === Water Drops ===
  function spawnFallingDrop(t: number) {
    const size = 60 + Math.random() * 80
    fallingDrops.push({
      x: Math.random() * W,
      y: -size,
      vy: 200 + Math.random() * 300,
      size,
      birth: t,
    })
  }

  function drawWaterDrops(t: number) {
    ctx.fillStyle = '#030303'
    ctx.fillRect(0, 0, W, H)

    const lightGrad = ctx.createRadialGradient(W * 0.5, H * 0.3, 0, W * 0.5, H * 0.3, H * 0.8)
    lightGrad.addColorStop(0, 'rgba(150,150,150,0.04)')
    lightGrad.addColorStop(1, 'rgba(0,0,0,0)')
    ctx.fillStyle = lightGrad
    ctx.fillRect(0, 0, W, H)

    // Spawn drops
    const spawnInterval = 1.5 + Math.random() * 2
    if (t - lastSplashSpawn > spawnInterval) {
      spawnFallingDrop(t)
      lastSplashSpawn = t
    }

    if (fallingDrops.length === 0 && splashes.length === 0) {
      for (let i = 0; i < 3; i++) {
        splashes.push({
          x: W * 0.2 + Math.random() * W * 0.6,
          y: H * 0.3 + Math.random() * H * 0.4,
          birth: t - 1 - Math.random() * 3,
          size: 20 + Math.random() * 35,
        })
      }
    }

    const dt = 1 / 60
    for (let i = fallingDrops.length - 1; i >= 0; i--) {
      const drop = fallingDrops[i]
      drop.y += drop.vy * dt
      drop.vy += 400 * dt

      const surfaceY = H * 0.3 + Math.random() * H * 0.4
      if (drop.y >= surfaceY) {
        splashes.push({ x: drop.x, y: drop.y, birth: t, size: drop.size })
        fallingDrops.splice(i, 1)
        continue
      }

      const { x, y, size } = drop
      const dropR = size * 0.4

      ctx.beginPath()
      ctx.moveTo(x, y - dropR * 2)
      ctx.quadraticCurveTo(x + dropR, y - dropR * 0.5, x + dropR * 0.6, y + dropR * 0.3)
      ctx.quadraticCurveTo(x, y + dropR, x - dropR * 0.6, y + dropR * 0.3)
      ctx.quadraticCurveTo(x - dropR, y - dropR * 0.5, x, y - dropR * 2)

      const dropGrad = ctx.createRadialGradient(x - dropR * 0.2, y - dropR * 0.3, 0, x, y, dropR)
      dropGrad.addColorStop(0, 'rgba(200,200,200,0.7)')
      dropGrad.addColorStop(0.4, 'rgba(100,100,100,0.5)')
      dropGrad.addColorStop(1, 'rgba(30,30,30,0.3)')
      ctx.fillStyle = dropGrad
      ctx.fill()

      ctx.fillStyle = 'rgba(240,240,240,0.7)'
      ctx.beginPath()
      ctx.arc(x - dropR * 0.15, y - dropR * 0.5, dropR * 0.15, 0, Math.PI * 2)
      ctx.fill()
    }

    // Ripples
    for (let i = splashes.length - 1; i >= 0; i--) {
      const splash = splashes[i]
      const age = t - splash.birth
      if (age > 6) { splashes.splice(i, 1); continue }

      const { x, y, size } = splash

      if (age < 0.4) {
        const splashH = size * 2 * (1 - age / 0.4)
        const splashW = size * 0.15
        const colGrad = ctx.createLinearGradient(x, y - splashH, x, y)
        colGrad.addColorStop(0, `rgba(200,200,200,${0.6 * (1 - age / 0.4)})`)
        colGrad.addColorStop(1, `rgba(80,80,80,${0.25 * (1 - age / 0.4)})`)
        ctx.fillStyle = colGrad
        ctx.beginPath()
        ctx.moveTo(x - splashW, y)
        ctx.quadraticCurveTo(x - splashW * 0.3, y - splashH * 0.7, x, y - splashH)
        ctx.quadraticCurveTo(x + splashW * 0.3, y - splashH * 0.7, x + splashW, y)
        ctx.fill()

        for (let d = 0; d < 5; d++) {
          const angle = -Math.PI / 2 + (d / 4 - 0.5) * Math.PI * 0.6
          const dist = size * 0.5 * age * 5
          const ddx = x + Math.cos(angle) * dist
          const ddy = y + Math.sin(angle) * dist + age * age * 200
          const dr = 1.5 * (1 - age / 0.4)
          if (dr > 0) {
            ctx.fillStyle = `rgba(180,180,180,${0.5 * (1 - age / 0.4)})`
            ctx.beginPath()
            ctx.arc(ddx, ddy, dr, 0, Math.PI * 2)
            ctx.fill()
          }
        }
      }

      const numRipples = 5
      for (let r = 0; r < numRipples; r++) {
        const rippleDelay = r * 0.3
        const rippleAge = age - rippleDelay
        if (rippleAge < 0) continue

        const radius = size + rippleAge * 80
        const fade = Math.max(0, 1 - rippleAge / 4)
        const thickness = 1 + (1 - fade) * 0.5

        ctx.strokeStyle = `rgba(180,180,180,${fade * 0.25})`
        ctx.lineWidth = thickness
        ctx.beginPath()
        ctx.ellipse(x, y, radius, radius * 0.35, 0, 0, Math.PI * 2)
        ctx.stroke()

        ctx.strokeStyle = `rgba(220,220,220,${fade * 0.1})`
        ctx.lineWidth = 0.5
        ctx.beginPath()
        ctx.ellipse(x, y - 1, radius, radius * 0.35, 0, Math.PI * 0.8, Math.PI * 1.2)
        ctx.stroke()
      }

      if (age < 1) {
        const glowFade = 1 - age
        const glowGrad = ctx.createRadialGradient(x, y, 0, x, y, size * 0.5)
        glowGrad.addColorStop(0, `rgba(180,180,180,${glowFade * 0.2})`)
        glowGrad.addColorStop(1, 'rgba(0,0,0,0)')
        ctx.fillStyle = glowGrad
        ctx.beginPath()
        ctx.arc(x, y, size * 0.5, 0, Math.PI * 2)
        ctx.fill()
      }
    }

    drawVignette(ctx, W, H, 0.7)
  }

  // === Overlay (grain only, transparent background) ===
  function drawOverlay(_t: number) {
    ctx.clearRect(0, 0, W, H)
  }

  // === Mode dispatch ===
  const modes: Record<NonNullable<GrainMode>, (t: number) => void> = {
    'overlay': drawOverlay,
    'still-life': drawStillLife,
    'darkroom': drawDarkroom,
    'spotlight': drawSpotlight,
    'typography': drawTypography,
    'topographic': drawTopographicMode,
    'moon': drawMoon,
    'video': drawVideo,
    'void': drawVoid,
    'corridor': drawCorridor,
    'water-drops': drawWaterDrops,
  }

  function render() {
    const t = performance.now() / 1000
    const drawFn = modes[mode ?? 'still-life']
    if (drawFn) drawFn(t)

    if (grainIntensity > 0) applyGrain(ctx, W, H, grainIntensity)

    animId = requestAnimationFrame(render)
  }

  resize()
  window.addEventListener('resize', resize)

  return {
    start() { render() },
    destroy() {
      cancelAnimationFrame(animId)
      window.removeEventListener('resize', resize)
      if (videoEl) {
        videoEl.pause()
        videoEl = null
      }
    },
    update(newOpts) {
      if ('grain' in newOpts) grainIntensity = newOpts.grain as number
      if ('mode' in newOpts) {
        const newMode = newOpts.mode as GrainMode
        if (newMode !== mode) {
          mode = newMode
          startTime = performance.now() / 1000
          if (mode !== 'video' && videoEl) videoEl.pause()
        }
      }
      if ('videoSrc' in newOpts) {
        const src = newOpts.videoSrc as string
        if (src) {
          if (!videoEl) {
            videoEl = document.createElement('video')
            videoEl.loop = true
            videoEl.muted = true
            videoEl.playsInline = true
            videoEl.style.display = 'none'
            document.body.appendChild(videoEl)
          }
          videoEl.src = src
        }
      }
      if ('videoContrast' in newOpts) videoContrast = newOpts.videoContrast as number
      if ('videoBrightness' in newOpts) videoBrightness = newOpts.videoBrightness as number
      if ('videoInvert' in newOpts) videoInvert = newOpts.videoInvert as boolean
    },
    resize,
  }
}
