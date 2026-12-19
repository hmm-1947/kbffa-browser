use crate::{config::*, physics::Vec3};
use std::collections::HashMap;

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
    pub open_passages: HashMap<(i32, i32, i32), u16>,
}

impl World {
    pub fn new() -> Self {
        Self::sized(WORLD_SX, WORLD_SY, WORLD_SZ, WORLD_OX, 0, WORLD_OZ)
    }

    pub fn sized(sx: i32, sy: i32, sz: i32, ox: i32, oy: i32, oz: i32) -> Self {
        World { data: vec![0u16; (sx * sy * sz) as usize], sx, sy, sz, ox, oy, oz, solid: Vec::new(), shapes: Vec::new(), flags: Vec::new(), open_passages: HashMap::new() }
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
        if id == 0 || self.open_passages.get(&(x, y, z)) == Some(&id) {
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
