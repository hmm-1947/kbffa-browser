use crate::{config::*, physics::Vec3};

pub const SCAFFOLDING: u16 = 8192;
pub const SCAFFOLDING_BOTTOM: u16 = 16384;

pub struct World {
    pub data: Vec<u16>,
    pub sx: i32,
    pub sy: i32,
    pub sz: i32,
    pub ox: i32,
    pub oy: i32,
    pub oz: i32,
    pub solid: Vec<bool>,
    pub shapes: Vec<Vec<[f64; 6]>>,
    pub flags: Vec<u16>,
}

impl World {
    pub fn new() -> Self {
        Self::sized(WORLD_SX, WORLD_SY, WORLD_SZ, WORLD_OX, 0, WORLD_OZ)
    }

    pub fn sized(sx: i32, sy: i32, sz: i32, ox: i32, oy: i32, oz: i32) -> Self {
        World { data: vec![0u16; (sx * sy * sz) as usize], sx, sy, sz, ox, oy, oz, solid: Vec::new(), shapes: Vec::new(), flags: Vec::new() }
    }

    pub fn in_bounds(&self, x: i32, y: i32, z: i32) -> bool {
        let ix = x + self.ox;
        let iy = y + self.oy;
        let iz = z + self.oz;
        ix >= 0 && ix < self.sx && iy >= 0 && iy < self.sy && iz >= 0 && iz < self.sz
    }

    #[inline]
    fn index(&self, x: i32, y: i32, z: i32) -> usize {
        (((y + self.oy) * self.sz + z + self.oz) * self.sx + x + self.ox) as usize
    }

    pub fn get(&self, x: i32, y: i32, z: i32) -> u16 {
        if !self.in_bounds(x, y, z) {
            return 0;
        }
        self.data[self.index(x, y, z)]
    }

    pub fn set(&mut self, x: i32, y: i32, z: i32, id: u16) -> bool {
        if !self.in_bounds(x, y, z) {
            return false;
        }
        let i = self.index(x, y, z);
        self.data[i] = id;
        true
    }

    pub fn is_solid(&self, x: i32, y: i32, z: i32) -> bool {
        let id = self.get(x, y, z);
        id != 0 && self.solid.get(id as usize).copied().unwrap_or(true)
    }

    pub fn flags_at(&self, x: i32, y: i32, z: i32) -> u16 {
        if self.flags.is_empty() {
            return 0;
        }
        self.flags.get(self.get(x, y, z) as usize).copied().unwrap_or(0)
    }

    pub fn fluid_flags(&self, pos: &Vec3) -> u16 {
        if self.flags.is_empty() { return 0; }
        let mut flags = 0;
        let feet = (pos.y + 0.1).floor() as i32;
        let body = (pos.y + 0.9).floor() as i32;
        for x in (pos.x - 0.299).floor() as i32..=(pos.x + 0.299).floor() as i32 {
            for z in (pos.z - 0.299).floor() as i32..=(pos.z + 0.299).floor() as i32 {
                flags |= self.flags_at(x, feet, z) | self.flags_at(x, body, z);
            }
        }
        flags
    }

    pub fn boxes_at(&self, x: i32, y: i32, z: i32, out: &mut Vec<[f64; 6]>) {
        let id = self.get(x, y, z);
        if id == 0 {
            return;
        }
        let (fx, fy, fz) = (x as f64, y as f64, z as f64);
        if self.shapes.is_empty() {
            if self.solid.get(id as usize).copied().unwrap_or(true) {
                out.push([fx, fy, fz, fx + 1.0, fy + 1.0, fz + 1.0]);
            }
            return;
        }
        if let Some(list) = self.shapes.get(id as usize) {
            for b in list {
                out.push([fx + b[0], fy + b[1], fz + b[2], fx + b[3], fy + b[4], fz + b[5]]);
            }
        }
    }
}

const fn center_spawn(y: f64) -> Vec3 {
    Vec3 { x: 0.5, y, z: 0.5 }
}

const ARENAS: &[(&str, Vec3, &[u8])] = &[
    ("Natural", center_spawn(101.0), include_bytes!("../data/map.bin")),
    ("Red Desert", center_spawn(101.0), include_bytes!("../../public/maps/red-desert.bin")),
    ("KB Space", center_spawn(101.0), include_bytes!("../../public/maps/kb-space.bin")),
    ("KB Mushroom", center_spawn(101.0), include_bytes!("../../public/maps/kb-mushroom.bin")),
    ("Ocean Works", center_spawn(126.0), include_bytes!("../../public/maps/ocean-works.bin")),
    ("Speedway", center_spawn(101.0), include_bytes!("../../public/maps/speedway.bin")),
    ("Halloween", center_spawn(138.0), include_bytes!("../../public/maps/halloween.bin")),
    ("Turtle Isles", center_spawn(138.0), include_bytes!("../../public/maps/turtle-isles.bin")),
    ("Terracotta Isles", Vec3 { x: 2.5, y: 151.0, z: -7.5 }, include_bytes!("../../public/maps/terracotta-isles.bin")),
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

const PARKOUR_BIN: &[u8] = include_bytes!("../../public/maps/parkour.bin");
pub const PARKOUR_JSON: &str = include_str!("../../public/maps/parkour.json");
const PARKOUR_SHAPES: &str = include_str!("../../public/maps/parkour-shapes.json");

pub struct ParkourMeta {
    pub spawn: (f64, f64, f64),
    pub palette: Vec<String>,
}

pub fn passable(state: &str) -> bool {
    let name = state.split('[').next().unwrap_or(state).trim_start_matches("minecraft:");
    const EXACT: &[&str] = &[
        "air", "light", "water", "lava", "bubble_column", "structure_void", "end_gateway", "fire", "soul_fire", "redstone_wire",
        "tripwire", "short_grass", "tall_grass", "fern", "large_fern", "dead_bush", "vine", "sugar_cane", "kelp", "kelp_plant",
        "seagrass", "tall_seagrass", "rail", "powered_rail", "detector_rail", "activator_rail", "lever", "torch", "wall_torch",
        "redstone_torch", "redstone_wall_torch", "soul_torch", "soul_wall_torch", "cobweb", "nether_portal", "end_portal",
        "weeping_vines", "weeping_vines_plant", "twisting_vines", "twisting_vines_plant", "warped_roots", "crimson_roots",
        "nether_sprouts", "warped_fungus", "crimson_fungus", "brown_mushroom", "red_mushroom", "wheat", "carrots", "potatoes",
        "beetroots", "sweet_berry_bush", "bamboo_sapling", "glow_lichen", "hanging_roots", "spore_blossom", "moving_piston",
        "dandelion", "poppy", "blue_orchid", "allium", "azure_bluet", "red_tulip", "orange_tulip", "white_tulip", "pink_tulip",
        "oxeye_daisy", "cornflower", "lily_of_the_valley", "wither_rose", "sunflower", "lilac", "rose_bush", "peony", "sea_pickle",
    ];
    EXACT.contains(&name)
        || name.ends_with("_sign")
        || name.ends_with("_banner")
        || name.ends_with("_pressure_plate")
        || name.ends_with("_button")
        || name.ends_with("_sapling")
        || name.ends_with("coral")
        || name.ends_with("coral_fan")
}

pub fn build_parkour() -> (World, ParkourMeta) {
    let v: serde_json::Value = serde_json::from_str(PARKOUR_JSON).expect("parkour.json");
    let min: Vec<i32> = v["min"].as_array().unwrap().iter().map(|n| n.as_i64().unwrap() as i32).collect();
    let size: Vec<i32> = v["size"].as_array().unwrap().iter().map(|n| n.as_i64().unwrap() as i32).collect();
    let palette: Vec<String> = v["palette"].as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect();
    let mut w = World::sized(size[0], size[1], size[2], -min[0], -min[1], -min[2]);
    w.solid = palette.iter().map(|s| !passable(s)).collect();
    let sh: serde_json::Value = serde_json::from_str(PARKOUR_SHAPES).expect("parkour-shapes.json");
    w.shapes = sh["boxes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| match e {
            serde_json::Value::Array(a) => {
                let n: Vec<f64> = a.iter().map(|v| v.as_f64().unwrap()).collect();
                n.chunks_exact(6).map(|c| [c[0], c[1], c[2], c[3], c[4], c[5]]).collect()
            }
            v if v.as_i64() == Some(1) => vec![[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]],
            _ => Vec::new(),
        })
        .collect();
    w.flags = sh["flags"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as u16).collect();
    let mut at = 0usize;
    for c in PARKOUR_BIN.chunks_exact(6) {
        let count = u32::from_le_bytes([c[0], c[1], c[2], c[3]]) as usize;
        let id = u16::from_le_bytes([c[4], c[5]]);
        w.data[at..at + count].fill(id);
        at += count;
    }
    let s = &v["spawn"];
    let spawn = (s["x"].as_f64().unwrap(), s["y"].as_f64().unwrap(), s["z"].as_f64().unwrap());
    (w, ParkourMeta { spawn, palette })
}
