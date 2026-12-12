export async function loadTerracottaIsles() {
  const response = await fetch('/maps/terracotta-isles.bin')
  if (!response.ok) throw new Error('Could not load Terracotta Isles')
  const runs = new DataView(await response.arrayBuffer())
  return {
    name: 'Terracotta Isles',
    spawn: { x: 0.5, y: 101, z: 0.5 },
    build(world) {
      let offset = 0
      for (let i = 0; i < runs.byteLength; i += 5) {
        const end = offset + runs.getUint32(i, true)
        const id = runs.getUint8(i + 4)
        if (id) {
          world.data.fill(id, offset, end)
          for (let j = offset; j < end; j++) world.mark(j % world.sx - world.ox, Math.floor(j / (world.sx * world.sz)), Math.floor(j / world.sx) % world.sz - world.oz)
        }
        offset = end
      }
    }
  }
}
