import * as THREE from 'three'
import { blockTextureNames } from './blocks.js'

const CATS = {
  blocks: blockTextureNames(),
  items: ['stick', 'bow_standby', 'bow_pulling_0', 'bow_pulling_1', 'bow_pulling_2', 'arrow', 'ender_pearl', 'feather'],
  entity: ['steve', 'bot_jason', 'bot_maya', 'bot_theo', 'bot_nina', 'bot_eli', 'bot_ivy'],
  gui: ['hotbar', 'hotbar_selected', 'crosshair', 'logo', 'edition'],
  font: ['ascii']
}

const images = {}
const version = Date.now()

export function drawSkinFace(context, image, x, y, size) {
  if (!image || image.width < 48 || image.height < 16) return
  let source = image
  if (image.data) {
    source = document.createElement('canvas')
    source.width = image.width
    source.height = image.height
    source.getContext('2d').putImageData(
      new ImageData(new Uint8ClampedArray(image.data), image.width, image.height), 0, 0
    )
  }
  context.drawImage(source, 8, 8, 8, 8, x, y, size, size)
  context.drawImage(source, 40, 8, 8, 8, x, y, size, size)
}

function missing() {
  const c = document.createElement('canvas')
  c.width = c.height = 16
  const g = c.getContext('2d')
  g.fillStyle = '#000'
  g.fillRect(0, 0, 16, 16)
  g.fillStyle = '#f0f'
  g.fillRect(0, 0, 8, 8)
  g.fillRect(8, 8, 8, 8)
  return c
}

function load(cat, name) {
  return new Promise((res) => {
    const i = new Image()
    i.onload = () => {
      images[`${cat}/${name}`] = i
      res()
    }
    i.onerror = () => {
      console.warn(`missing texture: textures/${cat}/${name}.png`)
      images[`${cat}/${name}`] = missing()
      res()
    }
    i.src = `/textures/${cat}/${name}.png?v=${version}`
  })
}

export async function loadTextures() {
  await Promise.all(Object.entries(CATS).flatMap(([c, ns]) => ns.map((n) => load(c, n))))
}

export async function loadBlockTextures(names) {
  const add = names.filter((n) => !CATS.blocks.includes(n))
  CATS.blocks.push(...add)
  await Promise.all(add.map((n) => load('blocks', n)))
}

export const img = (cat, name) => images[`${cat}/${name}`]
export const url = (cat, name) => `/textures/${cat}/${name}.png?v=${version}`

export function makeTexture(cat, name) {
  const t = new THREE.Texture(img(cat, name))
  t.magFilter = THREE.NearestFilter
  t.minFilter = THREE.NearestFilter
  t.generateMipmaps = false
  t.colorSpace = THREE.SRGBColorSpace
  t.needsUpdate = true
  return t
}

export function buildAtlas() {
  const frameCount = (im) => im.height % im.width === 0 ? im.height / im.width : 1
  const staticNames = []
  const animatedNames = []
  for (const name of CATS.blocks) {
    const list = frameCount(img('blocks', name)) > 1 ? animatedNames : staticNames
    list.push(name)
  }
  const names = staticNames.concat(animatedNames)
  // Keep every sprite in a power-of-two cell.  That lets each mip level keep
  // one isolated copy of every block texture instead of filtering into the
  // neighbouring atlas cell.
  const maxTile = Math.max(16, ...names.map((n) => img('blocks', n).width))
  const tile = THREE.MathUtils.ceilPowerOfTwo(maxTile)
  const cols = THREE.MathUtils.ceilPowerOfTwo(Math.ceil(Math.sqrt(names.length)))
  const rows = THREE.MathUtils.ceilPowerOfTwo(Math.ceil(names.length / cols))
  const canvas = document.createElement('canvas')
  canvas.width = cols * tile
  canvas.height = rows * tile
  const g = canvas.getContext('2d')
  g.imageSmoothingEnabled = false
  const map = {}
  names.forEach((n, i) => {
    const cx = i % cols
    const cy = Math.floor(i / cols)
    const im = img('blocks', n)
    g.drawImage(im, 0, 0, im.width, Math.min(im.height, im.width), cx * tile, cy * tile, tile, tile)
    const e = 0.02
    map[n] = [
      (cx * tile + e) / canvas.width,
      1 - ((cy + 1) * tile - e) / canvas.height,
      ((cx + 1) * tile - e) / canvas.width,
      1 - (cy * tile + e) / canvas.height
    ]
  })

  // WebGL's automatic atlas mipmaps blend adjacent block textures, causing
  // coloured seams.  Generate every level tile-by-tile instead: distant
  // blocks receive stable, averaged texels without borrowing a neighbour.
  const mipmaps = [canvas]
  for (let size = tile >> 1; size >= 1; size >>= 1) {
    const mip = document.createElement('canvas')
    mip.width = cols * size
    mip.height = rows * size
    const mg = mip.getContext('2d')
    mg.imageSmoothingEnabled = true
    names.forEach((n, i) => {
      const im = img('blocks', n)
      const cx = i % cols
      const cy = Math.floor(i / cols)
      mg.drawImage(im, 0, 0, im.width, Math.min(im.height, im.width), cx * size, cy * size, size, size)
    })
    mipmaps.push(mip)
  }
  const texture = new THREE.CanvasTexture(canvas)
  texture.magFilter = THREE.NearestFilter
  texture.minFilter = THREE.NearestMipmapLinearFilter
  texture.generateMipmaps = false
  texture.mipmaps = mipmaps
  texture.colorSpace = THREE.SRGBColorSpace
  texture.needsUpdate = true
  // Animated cells are grouped into short rows. Upload those dirty strips
  // only, at each mip level, instead of re-uploading the entire atlas.
  const strips = []
  for (let i = staticNames.length; i < names.length;) {
    const column = i % cols
    const row = Math.floor(i / cols)
    const end = Math.min(i + cols - column, names.length)
    const frames = names.slice(i, end).map(n => img('blocks', n))
    const levels = mipmaps.map((mip, level) => {
      const size = tile >> level
      const strip = document.createElement('canvas')
      strip.width = frames.length * size
      strip.height = size
      const context = strip.getContext('2d')
      context.imageSmoothingEnabled = level > 0
      return {
        context, size, strip,
        x: column * size,
        y: mip.height - (row + 1) * size,
      }
    })
    strips.push({ frames, levels })
    i = end
  }
  const animate = (renderer, frame) => {
    if (!strips.length) return
    renderer.initTexture(texture)
    const gl = renderer.getContext()
    // Upload each whole strip. Three.js restores its unpack offsets after any
    // partial uploads, so these copies can use the default zero offsets.
    renderer.state.bindTexture(gl.TEXTURE_2D, renderer.properties.get(texture).__webglTexture)
    gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, texture.flipY)
    gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, texture.premultiplyAlpha)
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, texture.unpackAlignment)
    try {
      for (const { frames, levels } of strips) {
        for (let level = 0; level < levels.length; level++) {
          const { context, size, strip, x, y } = levels[level]
          context.clearRect(0, 0, strip.width, size)
          for (let i = 0; i < frames.length; i++) {
            const image = frames[i]
            const w = image.width
            const row = frame % frameCount(image)
            context.drawImage(image, 0, row * w, w, w, i * size, 0, size, size)
          }
          gl.texSubImage2D(gl.TEXTURE_2D, level, x, y, gl.RGBA, gl.UNSIGNED_BYTE, strip)
        }
      }
    } finally {
      renderer.state.unbindTexture()
    }
  }
  return { texture, uv: (n) => map[n], animate }
}
