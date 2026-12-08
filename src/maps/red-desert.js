// Red Desert by NikStudios. Runs contain a little-endian length and a block ID.
export async function loadRedDesert() {
  const response = await fetch('/maps/red-desert.bin')
  if (!response.ok) throw new Error('Could not load Red Desert')
  const runs = new DataView(await response.arrayBuffer())
  return {
    name: 'Red Desert',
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
