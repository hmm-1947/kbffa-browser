use crate::{physics::Vec3, world::World};

const fn center_spawn(y: f64) -> Vec3 {
    Vec3 { x: 0.5, y, z: 0.5 }
}

const ARENAS: &[(&str, Vec3, &[u8])] = &[
    ("Natural", center_spawn(101.0), include_bytes!("../../data/map.bin")),
    ("Red Desert", center_spawn(101.0), include_bytes!("../../../public/maps/red-desert.bin")),
    ("KB Space", center_spawn(101.0), include_bytes!("../../../public/maps/kb-space.bin")),
    ("KB Mushroom", center_spawn(101.0), include_bytes!("../../../public/maps/kb-mushroom.bin")),
    ("Ocean Works", center_spawn(126.0), include_bytes!("../../../public/maps/ocean-works.bin")),
    ("Speedway", center_spawn(101.0), include_bytes!("../../../public/maps/speedway.bin")),
    ("Halloween", center_spawn(138.0), include_bytes!("../../../public/maps/halloween.bin")),
    ("Turtle Isles", center_spawn(138.0), include_bytes!("../../../public/maps/turtle-isles.bin")),
    ("Terracotta Isles", Vec3 { x: 2.5, y: 151.0, z: -7.5 }, include_bytes!("../../../public/maps/terracotta-isles.bin")),
];

pub fn build_map(world: &mut World, revision: usize) -> (&'static str, Vec3) {
    let (name, spawn, map) = ARENAS[revision % ARENAS.len()];
    let mut at = 0usize;
    for chunk in map.chunks_exact(5) {
        let count = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]) as usize;
        let id = chunk[4];
        world.data[at..at + count].fill(id as u16);
        at += count;
    }
    (name, spawn)
}

pub fn arena_index(revision: u64) -> usize { revision as usize % ARENAS.len() }

pub fn arena_version() -> &'static str {
    use std::hash::{Hash, Hasher};
    static VERSION: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    VERSION.get_or_init(|| {
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        for (name, spawn, map) in ARENAS {
            name.hash(&mut hash);
            spawn.x.to_bits().hash(&mut hash);
            spawn.y.to_bits().hash(&mut hash);
            spawn.z.to_bits().hash(&mut hash);
            map.hash(&mut hash);
        }
        hash.finish().to_string()
    })
}
pub fn arena_palette() -> std::ops::Range<u16> {
    1..crate::blocks::BLOCK_DEFS.len() as u16
}
