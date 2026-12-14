import * as THREE from 'three'
import { buildPlayerModel } from './models.js'

const SIZE = 64
const STORAGE_KEY = 'kbffa_skin_pixels'
const NAME_KEY = 'kbffa_skin_filename'

export function savedSkin() {
  try {
    return localStorage.getItem(STORAGE_KEY)
  } catch {
    return null
  }
}

export function savedSkinName() {
  try {
    return localStorage.getItem(NAME_KEY)
  } catch {
    return null
  }
}

export function saveSkin(pixels, filename) {
  if (pixels) {
    localStorage.setItem(STORAGE_KEY, pixels)
    try { localStorage.setItem(NAME_KEY, filename) } catch {}
  } else {
    localStorage.removeItem(STORAGE_KEY)
    localStorage.removeItem(NAME_KEY)
  }
}

export async function readSkin(file) {
  if (file.size > 256 * 1024) throw new Error('Choose a PNG under 256 KB.')
  const header = new DataView(await file.slice(0, 24).arrayBuffer())
  if (header.byteLength < 24 || header.getUint32(0) !== 0x89504e47 ||
      header.getUint32(4) !== 0x0d0a1a0a || header.getUint32(12) !== 0x49484452 ||
      header.getUint32(16) !== SIZE || header.getUint32(20) !== SIZE) {
    throw new Error('Choose a 64 × 64 PNG.')
  }
  const image = await createImageBitmap(file)
  try {
    const canvas = document.createElement('canvas')
    canvas.width = canvas.height = SIZE
    const ctx = canvas.getContext('2d')
    ctx.drawImage(image, 0, 0)
    return btoa(String.fromCharCode(...ctx.getImageData(0, 0, SIZE, SIZE).data))
  } finally {
    image.close()
  }
}

export function skinTexture(pixels, fallback) {
  if (!pixels || pixels.length !== 21848) return null
  try {
    const bytes = Uint8Array.from(atob(pixels), ch => ch.charCodeAt(0))
    if (bytes.length !== SIZE * SIZE * 4) return null
    if (fallback) {
      // Fill transparent base-arm pixels while preserving the optional sleeve.
      const canvas = document.createElement('canvas')
      canvas.width = 16
      canvas.height = 16
      const ctx = canvas.getContext('2d')
      ctx.drawImage(fallback, 40, 16, 16, 16, 0, 0, 16, 16)
      const arm = ctx.getImageData(0, 0, 16, 16).data
      for (let y = 0; y < 16; y++) {
        for (let x = 0; x < 16; x++) {
          const index = ((y + 16) * SIZE + x + 40) * 4
          if (bytes[index + 3] === 0) {
            const source = (y * 16 + x) * 4
            bytes.set(arm.subarray(source, source + 4), index)
          }
        }
      }
    }
    const texture = new THREE.DataTexture(bytes, SIZE, SIZE)
    texture.flipY = true
    texture.colorSpace = THREE.SRGBColorSpace
    texture.needsUpdate = true
    return texture
  } catch {
    return null
  }
}

export function createSkinPreview(canvas, texture) {
  const renderer = new THREE.WebGLRenderer({ canvas, alpha: true, antialias: true })
  renderer.setPixelRatio(Math.min(devicePixelRatio, 2))
  const scene = new THREE.Scene()
  const camera = new THREE.PerspectiveCamera(36, 4 / 5, 0.1, 10)
  camera.position.set(0, 1.25, 3.5)
  camera.lookAt(0, 0.92, 0)
  const player = buildPlayerModel(texture)
  scene.add(player.group)
  player.group.rotation.y = 0.4
  const reducedMotion = matchMedia('(prefers-reduced-motion: reduce)')
  let width = 0
  let height = 0
  return {
    setTexture(texture) {
      player.mat.map = player.overlay.map = texture
      player.group.rotation.y = 0.4
    },
    render(dt) {
      if (width !== canvas.clientWidth || height !== canvas.clientHeight) {
        width = canvas.clientWidth
        height = canvas.clientHeight
        if (!width || !height) return
        renderer.setSize(width, height, false)
        camera.aspect = width / height
        camera.updateProjectionMatrix()
      }
      if (!reducedMotion.matches) player.group.rotation.y += dt * 0.7
      renderer.render(scene, camera)
    }
  }
}
