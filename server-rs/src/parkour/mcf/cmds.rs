use super::exec::{ev, path_get};
use super::*;
use serde_json::{json, Value};

fn merge(into: &mut Value, from: &Value) {
    match (into, from) {
        (Value::Object(a), Value::Object(b)) => {
            for (k, v) in b {
                merge(a.entry(k.clone()).or_insert(Value::Null), v);
            }
        }
        (a, b) => *a = b.clone(),
    }
}

fn path_slot<'a>(root: &'a mut Value, path: &str) -> &'a mut Value {
    let mut cur = root;
    for part in path.split('.').filter(|p| !p.is_empty()) {
        let (key, idx) = match part.split_once('[') {
            Some((k, i)) => (k, i.trim_end_matches(']').parse::<usize>().ok()),
            None => (part, None),
        };
        if !cur.is_object() {
            *cur = json!({});
        }
        cur = cur.as_object_mut().unwrap().entry(key.to_string()).or_insert(Value::Null);
        if let Some(i) = idx {
            if !cur.is_array() {
                *cur = json!([]);
            }
            let a = cur.as_array_mut().unwrap();
            while a.len() <= i {
                a.push(Value::Null);
            }
            cur = &mut a[i];
        }
    }
    cur
}

fn ticks(s: &str) -> i64 {
    let (n, m) = if let Some(n) = s.strip_suffix('s') {
        (n, 20.0)
    } else if let Some(n) = s.strip_suffix('d') {
        (n, 24000.0)
    } else {
        (s.trim_end_matches('t'), 1.0)
    };
    (n.parse::<f64>().unwrap_or(0.0) * m) as i64
}

impl Mcf {
    fn apply_nbt(&mut self, id: u64) {
        let Some(e) = self.ent_mut(id) else { return };
        if let Some(p) = e.nbt.get("Pos").and_then(|p| p.as_array()) {
            if p.len() == 3 {
                e.pos = (p[0].as_f64().unwrap_or(0.0), p[1].as_f64().unwrap_or(0.0), p[2].as_f64().unwrap_or(0.0));
            }
        }
        if let Some(p) = e.nbt.get("Rotation").and_then(|p| p.as_array()) {
            if p.len() == 2 {
                e.rot = (p[0].as_f64().unwrap_or(0.0), p[1].as_f64().unwrap_or(0.0));
            }
        }
        if let Some(t) = e.nbt.get("Tags").and_then(|p| p.as_array()) {
            e.tags = t.iter().filter_map(|t| t.as_str().map(|s| s.to_string())).collect();
        }
        e.dirty = true;
    }

    fn move_ref(&mut self, env: &mut Env, r: Ref, pos: (f64, f64, f64), rot: Option<(f64, f64)>) {
        match r {
            Ref::P(id) => self.tp_player(env, id, pos, rot),
            Ref::E(id) => {
                if let Some(e) = self.ent_mut(id) {
                    e.pos = pos;
                    if let Some(r) = rot {
                        e.rot = r;
                    }
                    if let Some(o) = e.nbt.as_object_mut() {
                        o.remove("Pos");
                        o.remove("Rotation");
                    }
                    e.dirty = true;
                }
            }
        }
    }

    fn players_of(&self, env: &Env, ctx: &Ctx, sel: &str) -> Vec<u64> {
        self.select(env, ctx, sel).into_iter().filter_map(|r| match r { Ref::P(id) => Some(id), _ => None }).collect()
    }

    pub(super) fn summon(&mut self, env: &mut Env, kind: &str, pos: (f64, f64, f64), nbt: Value) {
        let kind = kind.trim_start_matches("minecraft:").to_string();
        if self.ents.len() > 1500 || matches!(kind.as_str(), "firework_rocket" | "lightning_bolt" | "experience_orb") {
            if kind == "firework_rocket" {
                env.events.push(ev("pk_particle", None, json!({ "name": "firework", "x": pos.0, "y": pos.1, "z": pos.2, "n": 40 })));
            }
            return;
        }
        let id = self.next_eid;
        self.next_eid += 1;
        let mut nbt = if nbt.is_object() { nbt } else { json!({}) };
        let o = nbt.as_object_mut().unwrap();
        o.remove("Pos");
        o.insert("id".into(), json!(format!("minecraft:{}", kind)));
        let tags = o.get("Tags").and_then(|a| a.as_array()).map(|a| a.iter().filter_map(|t| t.as_str().map(|s| s.to_string())).collect()).unwrap_or_default();
        let rot = o.get("Rotation").and_then(|a| a.as_array()).map(|a| (a.first().and_then(|v| v.as_f64()).unwrap_or(0.0), a.get(1).and_then(|v| v.as_f64()).unwrap_or(0.0))).unwrap_or((0.0, 0.0));
        let name = o.get("CustomName").and_then(|n| n.as_str().map(|s| s.to_string()).or_else(|| n.get("text").and_then(|t| t.as_str()).map(|s| s.to_string())));
        let uuid = format!("00000000-0000-4000-8000-{:012x}", id);
        self.ents.push(McEntity { id, uuid, kind, pos, rot, tags, name, nbt, initial: false, dirty: true });
    }

    fn fill_pos(&self, t: &[String], ctx: &Ctx) -> Option<(i32, i32, i32)> {
        if t.len() < 3 {
            return None;
        }
        Some(self.block_pos(t, ctx))
    }

    fn data_target(&mut self, env: &Env, ctx: &Ctx, kind: &str, what: &str) -> Vec<Result<u64, String>> {
        match kind {
            "entity" => self.select(env, ctx, what).into_iter().filter_map(|r| match r { Ref::E(id) => Some(Ok(id)), _ => None }).collect(),
            "storage" => vec![Err(what.trim_start_matches("minecraft:").to_string())],
            _ => Vec::new(),
        }
    }

    fn data_root(&self, env: &Env, t: &Result<u64, String>) -> Value {
        match t {
            Ok(id) => self.entity_nbt(env, Ref::E(*id)).unwrap_or(Value::Null),
            Err(s) => self.storage.get(s).cloned().unwrap_or_else(|| json!({})),
        }
    }

    fn data_write(&mut self, t: &Result<u64, String>, v: Value) {
        match t {
            Ok(id) => {
                if let Some(e) = self.ent_mut(*id) {
                    e.nbt = v;
                    if let Some(n) = e.nbt.get("CustomName").and_then(|n| n.as_str()) {
                        e.name = Some(n.to_string());
                    }
                }
                self.apply_nbt(*id);
            }
            Err(s) => {
                self.storage.insert(s.clone(), v);
            }
        }
    }

    fn data(&mut self, env: &mut Env, t: &[String], ctx: &Ctx) -> i32 {
        let g = |k: usize| t.get(k).cloned().unwrap_or_default();
        let (op, kind) = (g(1), g(2));
        let (what, i) = if kind == "block" { (String::new(), 6) } else { (g(3), 4) };
        let targets = self.data_target(env, ctx, &kind, &what);
        match op.as_str() {
            "get" => {
                let Some(first) = targets.first() else {
                    return match self.select(env, ctx, &what).first() {
                        Some(r) => self.nbt_get(env, *r, &g(i)).and_then(|v| v.as_f64()).map_or(0, |v| (v * g(i + 1).parse().unwrap_or(1.0)).floor() as i32),
                        None => 0,
                    };
                };
                let root = self.data_root(env, first);
                match path_get(&root, &g(i)) {
                    Some(Value::Array(a)) => a.len() as i32,
                    Some(Value::String(s)) => s.len() as i32,
                    Some(v) => (v.as_f64().unwrap_or(1.0) * g(i + 1).parse().unwrap_or(1.0)).floor() as i32,
                    None => 0,
                }
            }
            "merge" => {
                let src = parse_snbt(&t[i.min(t.len())..].join(" "));
                for tg in &targets {
                    let mut root = self.data_root(env, tg);
                    merge(&mut root, &src);
                    self.data_write(tg, root);
                }
                targets.len() as i32
            }
            "remove" => {
                for tg in &targets {
                    let mut root = self.data_root(env, tg);
                    let path = g(i);
                    let (head, last) = match path.rsplit_once('.') {
                        Some((h, l)) => (h.to_string(), l.to_string()),
                        None => (String::new(), path.clone()),
                    };
                    if let Some(o) = path_slot(&mut root, &head).as_object_mut() {
                        o.remove(&last);
                    }
                    self.data_write(tg, root);
                }
                targets.len() as i32
            }
            "modify" => {
                let path = g(i);
                let mode = g(i + 1);
                let at = if mode == "insert" { i + 3 } else { i + 2 };
                let src = match g(at).as_str() {
                    "value" => Some(parse_snbt(&t[(at + 1).min(t.len())..].join(" "))),
                    "from" | "string" => {
                        let k = g(at + 1);
                        let w = g(at + 2);
                        let p = g(at + 3);
                        if k == "entity" {
                            self.select(env, ctx, &w).first().and_then(|r| self.nbt_get(env, *r, &p))
                        } else if k == "storage" {
                            self.storage_get(&w, &p)
                        } else {
                            None
                        }
                    }
                    _ => None,
                };
                let Some(src) = src else { return 0 };
                for tg in &targets {
                    let mut root = self.data_root(env, tg);
                    let slot = path_slot(&mut root, &path);
                    match mode.as_str() {
                        "set" => *slot = src.clone(),
                        "merge" => merge(slot, &src),
                        _ => {
                            if !slot.is_array() {
                                *slot = json!([]);
                            }
                            let a = slot.as_array_mut().unwrap();
                            if mode == "prepend" {
                                a.insert(0, src.clone());
                            } else {
                                a.push(src.clone());
                            }
                        }
                    }
                    self.data_write(tg, root);
                }
                targets.len() as i32
            }
            _ => 0,
        }
    }

    fn scoreboard(&mut self, env: &mut Env, t: &[String], ctx: &Ctx) -> i32 {
        let g = |k: usize| t.get(k).cloned().unwrap_or_default();
        if g(1) == "objectives" {
            match g(2).as_str() {
                "add" => {
                    self.scores.entry(g(3)).or_default();
                }
                "remove" => {
                    self.scores.remove(&g(3));
                }
                _ => {}
            }
            return 1;
        }
        let op = g(2);
        let holders = if g(3) == "*" {
            let mut h: HashSet<String> = HashSet::new();
            for m in self.scores.values() {
                h.extend(m.keys().cloned());
            }
            h.into_iter().collect()
        } else {
            self.holders(env, ctx, &g(3))
        };
        let obj = g(4);
        let num: i32 = g(5).parse().unwrap_or(0);
        let mut last = 0;
        for h in holders {
            match op.as_str() {
                "set" => {
                    self.set_score(&obj, &h, num);
                    last = num;
                }
                "add" | "remove" => {
                    let d = if op == "add" { num } else { -num };
                    last = self.score(&obj, &h).unwrap_or(0).wrapping_add(d);
                    self.set_score(&obj, &h, last);
                }
                "reset" => {
                    if obj.is_empty() {
                        for m in self.scores.values_mut() {
                            m.remove(&h);
                        }
                    } else if let Some(m) = self.scores.get_mut(&obj) {
                        m.remove(&h);
                    }
                    last = 1;
                }
                "get" => return self.score(&obj, &h).unwrap_or(0),
                "operation" => {
                    let kind = g(5);
                    let obj2 = g(7);
                    let sources = self.holders(env, ctx, &g(6));
                    for s in sources {
                        let a = self.score(&obj, &h).unwrap_or(0);
                        let b = self.score(&obj2, &s).unwrap_or(0);
                        let v = match kind.as_str() {
                            "=" => b,
                            "+=" => a.wrapping_add(b),
                            "-=" => a.wrapping_sub(b),
                            "*=" => a.wrapping_mul(b),
                            "/=" => if b == 0 { a } else { (a as f64 / b as f64).floor() as i32 },
                            "%=" => if b == 0 { a } else { a.rem_euclid(b) },
                            "<" => a.min(b),
                            ">" => a.max(b),
                            "><" => {
                                self.set_score(&obj2, &s, a);
                                b
                            }
                            _ => a,
                        };
                        self.set_score(&obj, &h, v);
                        last = v;
                    }
                }
                _ => {}
            }
        }
        last
    }

    pub fn cmd(&mut self, env: &mut Env, t: &[String], ctx: &Ctx) -> i32 {
        let g = |k: usize| t.get(k).cloned().unwrap_or_default();
        let from = |k: usize| t.get(k..).map(|s| s.join(" ")).unwrap_or_default();
        match t[0].as_str() {
            "function" => {
                let args = match g(2).as_str() {
                    "with" if g(3) == "storage" => {
                        let root = self.storage.get(g(4).trim_start_matches("minecraft:")).cloned().unwrap_or_else(|| json!({}));
                        path_get(&root, &g(5)).cloned()
                    }
                    "" => None,
                    _ => Some(parse_snbt(&from(2))),
                };
                let name = g(1);
                if let Some(tag) = name.strip_prefix('#') {
                    let list = if tag.ends_with("tick") { self.tick_funcs.clone() } else { Vec::new() };
                    let mut sum = 0_i32;
                    for f in list {
                        sum = sum.wrapping_add(self.call(env, &f, ctx));
                    }
                    return sum;
                }
                let prev = std::mem::replace(&mut self.args, args);
                let r = self.call(env, &name, ctx);
                self.args = prev;
                r
            }
            "return" => {
                let v = match g(1).as_str() {
                    "run" => self.line(env, &from(2), ctx),
                    "fail" => 0,
                    n => n.parse().unwrap_or(0),
                };
                self.ret = Some(v);
                v
            }
            "scoreboard" => self.scoreboard(env, t, ctx),
            "data" => self.data(env, t, ctx),
            "tag" => {
                let refs = self.select(env, ctx, &g(1));
                let (op, name) = (g(2), g(3));
                let mut n = 0;
                for r in refs {
                    let set = match r {
                        Ref::P(id) => Some(self.ptags.entry(id).or_default()),
                        Ref::E(id) => self.ent_mut(id).map(|e| &mut e.tags),
                    };
                    if let Some(set) = set {
                        let changed = if op == "add" { set.insert(name.clone()) } else if op == "remove" { set.remove(&name) } else { false };
                        n += changed as i32;
                    }
                }
                n
            }
            "kill" => {
                let refs = self.select(env, ctx, if t.len() > 1 { &t[1] } else { "@s" });
                let n = refs.len() as i32;
                for r in refs {
                    match r {
                        Ref::E(id) => {
                            self.ents.retain(|e| e.id != id);
                            self.removed.push(id);
                        }
                        Ref::P(id) => {
                            if let Some(s) = self.pspawn.get(&id).copied() {
                                self.tp_player(env, id, (s.0, s.1, s.2), Some((s.3, s.4)));
                            }
                        }
                    }
                }
                n
            }
            "damage" => {
                if g(2).parse::<f64>().unwrap_or(0.0) >= 20.0 {
                    return self.cmd(env, &["kill".to_string(), g(1)], ctx);
                }
                1
            }
            "tp" | "teleport" => {
                let is_coord = |s: &str| s.starts_with('~') || s.starts_with('^') || s.parse::<f64>().is_ok();
                let (targets, k) = if is_coord(&g(1)) {
                    (ctx.ent.into_iter().collect::<Vec<_>>(), 1)
                } else if t.len() == 2 {
                    (ctx.ent.into_iter().collect(), 1)
                } else {
                    (self.select(env, ctx, &g(1)), 2)
                };
                let n = targets.len() as i32;
                for r in targets {
                    let mut c = ctx.clone();
                    c.ent = Some(r);
                    if is_coord(&g(k)) {
                        let pos = self.coords(&t[k.min(t.len())..], ctx, true);
                        let rot = if g(k + 3) == "facing" {
                            let p = if g(k + 4) == "entity" {
                                self.select(env, &c, &g(k + 5)).first().and_then(|r| self.pos_rot(env, *r)).map(|p| p.0)
                            } else {
                                Some(self.coords(&t[(k + 4).min(t.len())..], ctx, false))
                            };
                            p.map(|p| {
                                let (dx, dy, dz) = (p.0 - pos.0, p.1 - pos.1, p.2 - pos.2);
                                ((-dx).atan2(dz).to_degrees(), (-dy).atan2((dx * dx + dz * dz).sqrt()).to_degrees())
                            })
                        } else if t.len() >= k + 5 {
                            let base = self.pos_rot(env, r).map(|p| p.1).unwrap_or(ctx.rot);
                            let rel = |s: &str, b: f64| if let Some(x) = s.strip_prefix('~') { b + x.parse().unwrap_or(0.0) } else { s.parse().unwrap_or(b) };
                            Some((rel(&g(k + 3), base.0), rel(&g(k + 4), base.1)))
                        } else {
                            None
                        };
                        self.move_ref(env, r, pos, rot);
                    } else if let Some((pos, rot)) = self.select(env, &c, &g(k)).first().and_then(|d| self.pos_rot(env, *d)) {
                        self.move_ref(env, r, pos, Some(rot));
                    }
                }
                n
            }
            "summon" => {
                let pos = if t.len() >= 5 { self.coords(&t[2..5], ctx, true) } else { ctx.pos };
                let nbt = if t.len() > 5 { parse_snbt(&from(5)) } else { Value::Null };
                self.summon(env, &g(1), pos, nbt);
                1
            }
            "setblock" => {
                let Some((x, y, z)) = self.fill_pos(&t[1..], ctx) else { return 0 };
                let Some(id) = self.block_id(&g(4)) else { return 0 };
                if g(5) == "keep" && env.world.get(x, y, z) != 0 {
                    return 0;
                }
                self.set_block(env, x, y, z, id);
                1
            }
            "fill" => {
                if t.len() < 8 {
                    return 0;
                }
                let a = self.block_pos(&t[1..4], ctx);
                let b = self.block_pos(&t[4..7], ctx);
                let Some(id) = self.block_id(&g(7)) else { return 0 };
                let (x0, x1, y0, y1, z0, z1) = (a.0.min(b.0), a.0.max(b.0), a.1.min(b.1), a.1.max(b.1), a.2.min(b.2), a.2.max(b.2));
                if (x1 - x0 + 1) as i64 * (y1 - y0 + 1) as i64 * (z1 - z0 + 1) as i64 > 40000 {
                    return 0;
                }
                let (mode, filter) = (g(8), g(9));
                let mut n = 0;
                for y in y0..=y1 {
                    for z in z0..=z1 {
                        for x in x0..=x1 {
                            let cur = env.world.get(x, y, z);
                            if mode == "keep" && cur != 0 {
                                continue;
                            }
                            if mode == "replace" && !filter.is_empty() && !self.block_matches(&filter, cur) {
                                continue;
                            }
                            let edge = x == x0 || x == x1 || y == y0 || y == y1 || z == z0 || z == z1;
                            if mode == "outline" && !edge {
                                continue;
                            }
                            let v = if mode == "hollow" && !edge { 0 } else { id };
                            if cur != v {
                                self.set_block(env, x, y, z, v);
                                n += 1;
                            }
                        }
                    }
                }
                n
            }
            "clone" => {
                if t.len() < 10 {
                    return 0;
                }
                let a = self.block_pos(&t[1..4], ctx);
                let b = self.block_pos(&t[4..7], ctx);
                let d = self.block_pos(&t[7..10], ctx);
                let (x0, y0, z0) = (a.0.min(b.0), a.1.min(b.1), a.2.min(b.2));
                let (x1, y1, z1) = (a.0.max(b.0), a.1.max(b.1), a.2.max(b.2));
                if (x1 - x0 + 1) as i64 * (y1 - y0 + 1) as i64 * (z1 - z0 + 1) as i64 > 40000 {
                    return 0;
                }
                let mut buf = Vec::new();
                for y in y0..=y1 {
                    for z in z0..=z1 {
                        for x in x0..=x1 {
                            let id = env.world.get(x, y, z);
                            if g(10) != "masked" || id != 0 {
                                buf.push((x - x0, y - y0, z - z0, id));
                            }
                        }
                    }
                }
                for (x, y, z, id) in &buf {
                    self.set_block(env, d.0 + x, d.1 + y, d.2 + z, *id);
                }
                buf.len() as i32
            }
            "playsound" => {
                let to = self.players_of(env, ctx, &g(3));
                let pos = if t.len() >= 7 { self.coords(&t[4..7], ctx, false) } else { ctx.pos };
                let vol: f64 = g(7).parse().unwrap_or(1.0);
                let pitch: f64 = g(8).parse().unwrap_or(1.0);
                for id in &to {
                    env.events.push(ev("pk_sound", Some(*id), json!({ "name": g(1).trim_start_matches("minecraft:"), "x": pos.0, "y": pos.1, "z": pos.2, "vol": vol, "pitch": pitch })));
                }
                to.len() as i32
            }
            "particle" => {
                if self.tick % 4 == 0 && env.events.len() < 200 {
                    let name = g(1).split('{').next().unwrap_or("").trim_start_matches("minecraft:").to_string();
                    let pos = if t.len() >= 5 { self.coords(&t[2..5], ctx, false) } else { ctx.pos };
                    env.events.push(ev("pk_particle", None, json!({ "name": name, "x": pos.0, "y": pos.1, "z": pos.2, "n": g(9).parse::<i32>().unwrap_or(1).clamp(1, 20) })));
                }
                1
            }
            "effect" => {
                let to = self.players_of(env, ctx, &g(2));
                for id in &to {
                    let Some(p) = env.players.get_mut(id) else { continue };
                    let name = g(3).trim_start_matches("minecraft:").to_string();
                    if g(1) == "clear" {
                        if name.is_empty() {
                            p.effects.clear();
                        } else {
                            p.effects.retain(|e| e.0 != name);
                        }
                    } else {
                        let dur = if g(4) == "infinite" { i32::MAX } else { g(4).parse::<i32>().unwrap_or(30).saturating_mul(20) };
                        let amp = g(5).parse::<i32>().unwrap_or(0);
                        p.effects.retain(|e| e.0 != name);
                        p.effects.push((name, dur, amp));
                    }
                }
                to.len() as i32
            }
            "spawnpoint" => {
                let to = if t.len() > 1 { self.players_of(env, ctx, &g(1)) } else { self.players_of(env, ctx, "@s") };
                let pos = if t.len() >= 5 { self.coords(&t[2..5], ctx, true) } else { ctx.pos };
                for id in &to {
                    let pitch = env.players.get(id).map_or(0.0, |p| p.pitch.to_degrees());
                    let yaw = g(5).parse().unwrap_or_else(|_| env.players.get(id).map_or(0.0, |p| p.yaw.to_degrees()));
                    self.pspawn.insert(*id, (pos.0, pos.1, pos.2, yaw, pitch));
                }
                to.len() as i32
            }
            "title" => {
                let to = self.players_of(env, ctx, &g(1));
                let slot = g(2);
                for id in &to {
                    let mut c = ctx.clone();
                    c.ent = Some(Ref::P(*id));
                    let data = match slot.as_str() {
                        "times" => json!({ "slot": slot, "in": ticks(&g(3)), "stay": ticks(&g(4)), "out": ticks(&g(5)) }),
                        "title" | "subtitle" | "actionbar" => json!({ "slot": slot, "text": self.text_json(env, &c, &from(3)) }),
                        _ => json!({ "slot": slot }),
                    };
                    env.events.push(ev("pk_title", Some(*id), data));
                }
                to.len() as i32
            }
            "tellraw" | "say" => {
                let to = if t[0] == "say" { self.players_of(env, ctx, "@a") } else { self.players_of(env, ctx, &g(1)) };
                for id in &to {
                    let text = if t[0] == "say" {
                        from(1)
                    } else {
                        let mut c = ctx.clone();
                        c.ent = Some(Ref::P(*id));
                        self.text_json(env, &c, &from(2))
                    };
                    env.events.push(ev("pk_chat", Some(*id), json!({ "text": text })));
                }
                to.len() as i32
            }
            "schedule" => {
                if g(1) == "clear" {
                    let name = g(2);
                    self.schedule.retain(|e| e.1 != name);
                } else if g(1) == "function" {
                    let name = g(2);
                    if g(4) != "append" {
                        self.schedule.retain(|e| e.1 != name);
                    }
                    self.schedule.push((self.tick + ticks(&g(3)).max(1), name));
                }
                1
            }
            "random" => {
                let r = range(&g(2));
                let (a, b) = (r.0.unwrap_or(0.0), r.1.unwrap_or(0.0));
                (a + (self.rand() * (b - a + 1.0)).floor()) as i32
            }
            "gamemode" => {
                let to = self.players_of(env, ctx, if t.len() > 2 { &t[2] } else { "@s" });
                for id in &to {
                    self.pmode.insert(*id, g(1));
                }
                to.len() as i32
            }
            "clear" => {
                let to = self.players_of(env, ctx, if t.len() > 1 { &t[1] } else { "@s" });
                if g(2).is_empty() || g(2).contains("elytra") {
                    for id in &to {
                        self.pelytra.remove(id);
                    }
                }
                to.len() as i32
            }
            "item" => {
                if g(1) == "replace" && g(2) == "entity" && g(4) == "armor.chest" {
                    for id in self.players_of(env, ctx, &g(3)) {
                        if from(5).contains("elytra") {
                            self.pelytra.insert(id);
                        } else {
                            self.pelytra.remove(&id);
                        }
                    }
                }
                1
            }
            _ => 0,
        }
    }
}
