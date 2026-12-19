import * as THREE from 'three'

// A small original pixel-art model with separate joints, tack and coat markings.
const COATS = ['#ddd6c6', '#cfaa72', '#9a512f', '#6e452f', '#292526', '#938b83', '#4e3429']

function tex(color, seed, marking = null) {
  const canvas = document.createElement('canvas')
  canvas.width = canvas.height = 16
  const g = canvas.getContext('2d')
  const rgb = new THREE.Color(color)
  g.fillStyle = color
  g.fillRect(0, 0, 16, 16)
  let state = (seed + 1) >>> 0
  for (let y = 0; y < 16; y++) {
    for (let x = 0; x < 16; x++) {
      state = (Math.imul(state, 1664525) + 1013904223) >>> 0
      const shade = 0.88 + ((state >>> 24) / 255) * 0.24
      if ((state & 3) === 0) {
        const pixel = rgb.clone().multiplyScalar(shade)
        g.fillStyle = `#${pixel.getHexString()}`
        g.fillRect(x, y, 1, 1)
      }
    }
  }
  if (marking) {
    g.fillStyle = marking
    for (const [x, y, w, h] of [[1, 2, 3, 2], [3, 4, 2, 3], [10, 8, 4, 3], [8, 10, 4, 2], [0, 13, 3, 2]]) {
      g.fillRect(x, y, w, h)
    }
  }
  const map = new THREE.CanvasTexture(canvas)
  map.colorSpace = THREE.SRGBColorSpace
  map.magFilter = THREE.NearestFilter
  map.minFilter = THREE.NearestFilter
  return map
}

export function buildHorseModel(variant = 3) {
  const root = new THREE.Group()
  const coat = COATS[variant & 255] || COATS[3]
  const pattern = (variant >>> 8) & 255
  const dark = (variant & 255) === 4 ? '#151316' : '#3a2620'
  const marking = pattern >= 2 ? '#ded4bc' : null
  let seed = variant
  const cube = (parent, color, w, h, d, x, y, z, pixels = false, spots = null) => {
    const material = pixels
      ? new THREE.MeshBasicMaterial({ map: tex(color, seed++, spots) })
      : new THREE.MeshBasicMaterial({ color })
    const m = new THREE.Mesh(new THREE.BoxGeometry(w, h, d), material)
    m.userData.own = true
    m.position.set(x, y, z)
    parent.add(m)
    return m
  }
  cube(root, coat, 0.76, 0.69, 1.42, 0, 1.05, -0.04, true, marking)
  const neck = new THREE.Group()
  neck.position.set(0, 1.27, 0.48)
  neck.rotation.x = 0.22
  root.add(neck)
  cube(neck, coat, 0.47, 0.83, 0.46, 0, 0.28, 0.04, true)
  cube(neck, dark, 0.16, 0.73, 0.2, 0, 0.34, -0.25, true)
  const head = new THREE.Group()
  head.position.set(0, 0.61, 0.17)
  neck.add(head)
  cube(head, coat, 0.43, 0.43, 0.67, 0, 0.05, 0.13, true)
  cube(head, '#725747', 0.37, 0.28, 0.37, 0, -0.12, 0.44, true)
  for (const side of [-1, 1]) {
    cube(head, coat, 0.13, 0.27, 0.15, side * 0.145, 0.36, -0.05, true)
    cube(head, '#b18b7b', 0.07, 0.16, 0.02, side * 0.145, 0.38, 0.035)
    cube(head, '#191719', 0.025, 0.1, 0.13, side * 0.224, 0.11, 0.27)
    cube(head, '#f0e4d2', 0.027, 0.035, 0.035, side * 0.227, 0.13, 0.3)
    cube(head, '#33251f', 0.07, 0.055, 0.013, side * 0.1, -0.07, 0.633)
    cube(head, '#422c22', 0.025, 0.06, 0.65, side * 0.22, -0.07, 0.13)
    cube(head, '#c0a375', 0.027, 0.08, 0.08, side * 0.235, -0.07, 0.38)
  }
  if (pattern !== 0) cube(head, '#e1d7c2', 0.14, 0.28, 0.018, 0, 0.12, 0.475, true)
  cube(head, '#422c22', 0.4, 0.055, 0.04, 0, -0.04, 0.63)
  cube(head, dark, 0.2, 0.14, 0.23, 0, 0.29, 0.03, true)

  const legs = []
  for (const z of [-0.55, 0.48]) {
    for (const x of [-0.25, 0.25]) {
      const joint = new THREE.Group()
      joint.position.set(x, 0.83, z)
      root.add(joint)
      cube(joint, coat, 0.21, 0.48, 0.23, 0, -0.2, 0, true)
      const sock = pattern === 1 || pattern === 2 ? '#d9ceb9' : dark
      cube(joint, sock, 0.16, 0.36, 0.17, 0, -0.56, 0, true)
      cube(joint, '#302c29', 0.21, 0.16, 0.23, 0, -0.75, 0.025, true)
      legs.push(joint)
    }
  }
  const tail = new THREE.Group()
  tail.position.set(0, 1.23, -0.72)
  tail.rotation.x = 0.32
  root.add(tail)
  cube(tail, dark, 0.19, 0.68, 0.2, 0, -0.27, -0.13, true)

  // Wool pad, leather saddle, pommel and cantle with hanging stirrups.
  cube(root, '#a64b34', 0.81, 0.11, 0.62, 0, 1.42, -0.12, true)
  cube(root, '#583623', 0.73, 0.13, 0.53, 0, 1.49, -0.12, true)
  cube(root, '#805035', 0.57, 0.13, 0.13, 0, 1.58, -0.36, true)
  cube(root, '#805035', 0.5, 0.12, 0.12, 0, 1.58, 0.13, true)
  for (const side of [-1, 1]) {
    cube(root, '#513223', 0.065, 0.43, 0.5, side * 0.4, 1.14, -0.12, true)
    cube(root, '#32231f', 0.055, 0.56, 0.09, side * 0.44, 1.03, -0.07)
    cube(root, '#b5a58a', 0.075, 0.07, 0.2, side * 0.44, 0.77, -0.07)
    const reins = cube(root, '#412b22', 0.027, 0.027, 0.83, side * 0.2, 1.65, 0.53)
    reins.rotation.x = -0.24
  }
  root.userData.horse = { legs, neck, tail, phase: 0, stride: 0 }
  return root
}

export function animateHorse(root, distance, dt) {
  const h = root.userData.horse
  if (!h) return
  h.phase += distance * 9
  h.stride += (Math.min(1, distance / Math.max(dt, 0.001) / 3) - h.stride) * Math.min(1, dt * 10)
  const swing = Math.sin(h.phase) * h.stride * 0.62
  h.legs.forEach((leg, i) => { leg.rotation.x = swing * (i === 0 || i === 3 ? 1 : -1) })
  h.neck.rotation.x = 0.22 + Math.cos(h.phase * 2) * h.stride * 0.07
  h.tail.rotation.x = 0.32 + Math.sin(h.phase) * h.stride * 0.14
  h.tail.rotation.z = Math.sin(h.phase * 0.5) * h.stride * 0.1
}
