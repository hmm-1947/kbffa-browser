use super::*;
use crate::game::GameEvent;
use serde_json::{json, Value};

pub fn ev(kind: &str, to: Option<u64>, extra: Value) -> GameEvent {
    GameEvent { kind: kind.to_string(), to, extra: Some(extra), ..Default::default() }
}

fn rel(tok: &str, base: f64, center: bool) -> f64 {
    if tok == "~" {
        base
    } else if let Some(r) = tok.strip_prefix('~') {
        base + r.parse::<f64>().unwrap_or(0.0)
    } else {
        match tok.parse::<f64>() {
            Ok(v) => {
                if center && !tok.contains('.') {
                    v + 0.5
                } else {
                    v
                }
            }
            Err(_) => base,
        }
    }
}

pub fn style_codes(color: &str) -> &'static str {
    match color {
        "black" => "0",
        "dark_blue" => "1",
        "dark_green" => "2",
        "dark_aqua" => "3",
        "dark_red" => "4",
        "dark_purple" => "5",
        "gold" => "6",
        "gray" => "7",
        "dark_gray" => "8",
        "blue" => "9",
        "green" => "a",
        "aqua" => "b",
        "red" => "c",
        "light_purple" => "d",
        "yellow" => "e",
        "white" => "f",
        _ => "f",
    }
}

#[derive(Clone, Default)]
pub(super) struct Style {
    color: Option<String>,
    bold: bool,
    italic: bool,
    underlined: bool,
    strike: bool,
}

impl Style {
    fn prefix(&self) -> String {
        let mut s = String::from("\u{a7}r");
        if let Some(c) = &self.color {
            s.push('\u{a7}');
            s.push_str(style_codes(c));
        }
        if self.bold {
            s.push_str("\u{a7}l");
        }
        if self.italic {
            s.push_str("\u{a7}o");
        }
        if self.underlined {
            s.push_str("\u{a7}n");
        }
        if self.strike {
            s.push_str("\u{a7}m");
        }
        s
    }
}

impl Mcf {
    pub fn call(&mut self, env: &mut Env, name: &str, ctx: &Ctx) -> i32 {
        let key = name.trim();
        // The datapack retires abandoned horses, but its ownership scores may
        // lag behind a new rider. Never retire a horse someone is mounted on.
        if key == "main:horse/kill/kill" && matches!(ctx.ent, Some(Ref::E(id)) if env.players.values().any(|p| p.horse == Some(id))) {
            return 0;
        }
        let Some(lines) = self.funcs.get(key).cloned() else { return 0 };
        if self.depth > 48 {
            return 0;
        }
        self.depth += 1;
        let saved = self.ret.take();
        let mut last = 0;
        for l in lines.iter() {
            if self.budget <= 0 {
                break;
            }
            self.budget -= 1;
            last = match l.strip_prefix('$') {
                Some(m) => {
                    let m = self.expand(m);
                    self.line(env, &m, ctx)
                }
                None => self.line(env, l, ctx),
            };
            if self.ret.is_some() {
                break;
            }
        }
        let r = self.ret.take();
        self.ret = saved;
        self.depth -= 1;
        r.unwrap_or(last)
    }

    fn expand(&self, line: &str) -> String {
        let mut out = line.to_string();
        if let Some(o) = self.args.as_ref().and_then(|a| a.as_object()) {
            for (k, v) in o {
                let v = v.as_str().map(|s| s.to_string()).unwrap_or_else(|| v.to_string());
                out = out.replace(&format!("$({})", k), &v);
            }
        }
        out
    }

    pub fn line(&mut self, env: &mut Env, line: &str, ctx: &Ctx) -> i32 {
        let line = line.trim().trim_start_matches('/');
        if line.is_empty() || line.starts_with('#') || line.starts_with('$') {
            return 0;
        }
        let t = tokens(line);
        if t.is_empty() {
            return 0;
        }
        match t[0].as_str() {
            "execute" => self.exec(env, &t[1..], ctx.clone()),
            _ => self.cmd(env, &t, ctx),
        }
    }

    fn finish_store(&mut self, ctx: &Ctx, result: i32) {
        for s in &ctx.stores {
            let v = if s.result { result } else { (result != 0) as i32 };
            for h in &s.holders {
                self.set_score(&s.obj, h, v);
            }
        }
    }

    pub fn holders(&self, env: &Env, ctx: &Ctx, tok: &str) -> Vec<String> {
        if tok.starts_with('@') {
            self.select(env, ctx, tok).into_iter().map(|r| self.holder_of(env, r)).collect()
        } else {
            vec![tok.to_string()]
        }
    }

    pub fn coords(&self, t: &[String], ctx: &Ctx, entity: bool) -> (f64, f64, f64) {
        if t.len() < 3 {
            return ctx.pos;
        }
        if t[0].starts_with('^') {
            let n = |s: &str| s.trim_start_matches('^').parse::<f64>().unwrap_or(0.0);
            let (l, u, f) = (n(&t[0]), n(&t[1]), n(&t[2]));
            let (yaw, pitch) = ctx.rot;
            let c = ((yaw + 90.0).to_radians().cos(), (yaw + 90.0).to_radians().sin());
            let (f2, f3) = ((-pitch).to_radians().cos(), (-pitch).to_radians().sin());
            let (f4, f5) = ((-pitch + 90.0).to_radians().cos(), (-pitch + 90.0).to_radians().sin());
            let fw = (c.0 * f2, f3, c.1 * f2);
            let up = (c.0 * f4, f5, c.1 * f4);
            let left = (-(fw.1 * up.2 - fw.2 * up.1), -(fw.2 * up.0 - fw.0 * up.2), -(fw.0 * up.1 - fw.1 * up.0));
            return (
                ctx.pos.0 + left.0 * l + up.0 * u + fw.0 * f,
                ctx.pos.1 + left.1 * l + up.1 * u + fw.1 * f,
                ctx.pos.2 + left.2 * l + up.2 * u + fw.2 * f,
            );
        }
        (rel(&t[0], ctx.pos.0, entity), rel(&t[1], ctx.pos.1, false), rel(&t[2], ctx.pos.2, entity))
    }

    pub fn block_pos(&self, t: &[String], ctx: &Ctx) -> (i32, i32, i32) {
        let c = self.coords(t, ctx, false);
        (c.0.floor() as i32, c.1.floor() as i32, c.2.floor() as i32)
    }

    fn exec(&mut self, env: &mut Env, t: &[String], ctx: Ctx) -> i32 {
        let mut ctx = ctx;
        let mut i = 0;
        while i < t.len() {
            if self.budget <= 0 {
                return 0;
            }
            match t[i].as_str() {
                "run" => {
                    let rest = t[i + 1..].join(" ");
                    let r = self.line(env, &rest, &ctx);
                    self.finish_store(&ctx, r);
                    return r;
                }
                "as" | "at" => {
                    let at = t[i] == "at";
                    let Some(sel) = t.get(i + 1) else { return 0 };
                    let refs = self.select(env, &ctx, sel);
                    let mut sum = 0_i32;
                    for r in refs {
                        let mut c = ctx.clone();
                        if at {
                            if let Some((p, rot)) = self.pos_rot(env, r) {
                                c.pos = p;
                                c.rot = rot;
                            } else {
                                continue;
                            }
                        } else {
                            c.ent = Some(r);
                        }
                        sum = sum.wrapping_add(self.exec(env, &t[i + 2..], c));
                    }
                    return sum;
                }
                "positioned" => {
                    if t.get(i + 1).map(|s| s.as_str()) == Some("as") {
                        let Some(sel) = t.get(i + 2) else { return 0 };
                        let refs = self.select(env, &ctx, sel);
                        let mut sum = 0_i32;
                        for r in refs {
                            if let Some((p, _)) = self.pos_rot(env, r) {
                                let mut c = ctx.clone();
                                c.pos = p;
                                sum = sum.wrapping_add(self.exec(env, &t[i + 3..], c));
                            }
                        }
                        return sum;
                    }
                    if t.get(i + 1).map(|s| s.as_str()) == Some("over") {
                        i += 3;
                        continue;
                    }
                    if t.len() >= i + 4 {
                        ctx.pos = self.coords(&t[i + 1..i + 4], &ctx, false);
                    }
                    i += 4;
                }
                "rotated" => {
                    if t.get(i + 1).map(|s| s.as_str()) == Some("as") {
                        let Some(sel) = t.get(i + 2) else { return 0 };
                        let refs = self.select(env, &ctx, sel);
                        let mut sum = 0_i32;
                        for r in refs {
                            if let Some((_, rot)) = self.pos_rot(env, r) {
                                let mut c = ctx.clone();
                                c.rot = rot;
                                sum = sum.wrapping_add(self.exec(env, &t[i + 3..], c));
                            }
                        }
                        return sum;
                    }
                    if t.len() >= i + 3 {
                        ctx.rot = (rel(&t[i + 1], ctx.rot.0, false), rel(&t[i + 2], ctx.rot.1, false));
                    }
                    i += 3;
                }
                "facing" => {
                    if t.get(i + 1).map(|s| s.as_str()) == Some("entity") {
                        let Some(sel) = t.get(i + 2) else { return 0 };
                        let eyes = t.get(i + 3).map(|s| s.as_str()) == Some("eyes");
                        let refs = self.select(env, &ctx, sel);
                        let mut sum = 0_i32;
                        for r in refs {
                            if let Some((p, _)) = self.pos_rot(env, r) {
                                let mut c = ctx.clone();
                                c.rot = face(ctx.pos, (p.0, p.1 + if eyes { 1.62 } else { 0.0 }, p.2));
                                sum = sum.wrapping_add(self.exec(env, &t[i + 4..], c));
                            }
                        }
                        return sum;
                    }
                    if t.len() >= i + 4 {
                        let p = self.coords(&t[i + 1..i + 4], &ctx, false);
                        ctx.rot = face(ctx.pos, p);
                    }
                    i += 4;
                }
                "align" => {
                    let axes = t.get(i + 1).cloned().unwrap_or_default();
                    if axes.contains('x') {
                        ctx.pos.0 = ctx.pos.0.floor();
                    }
                    if axes.contains('y') {
                        ctx.pos.1 = ctx.pos.1.floor();
                    }
                    if axes.contains('z') {
                        ctx.pos.2 = ctx.pos.2.floor();
                    }
                    i += 2;
                }
                "anchored" | "in" | "on" => {
                    i += 2;
                }
                "store" => {
                    let result = t.get(i + 1).map(|s| s.as_str()) == Some("result");
                    let kind = t.get(i + 2).cloned().unwrap_or_default();
                    match kind.as_str() {
                        "score" => {
                            let hs = self.holders(env, &ctx, t.get(i + 3).map(|s| s.as_str()).unwrap_or(""));
                            let obj = t.get(i + 4).cloned().unwrap_or_default();
                            ctx.stores.push(StoreT { result, holders: hs, obj });
                            i += 5;
                        }
                        "entity" | "storage" => i += 7,
                        "block" => i += 9,
                        _ => i += 5,
                    }
                }
                "if" | "unless" => {
                    let want = t[i] == "if";
                    let (pass, count, used) = self.cond(env, &ctx, &t[i + 1..]);
                    i += 1 + used;
                    if pass != want {
                        if !t[i..].iter().any(|s| s == "run") {
                            self.finish_store(&ctx, 0);
                        }
                        return 0;
                    }
                    ctx.count = if want { count } else { 1 };
                }
                _ => return 0,
            }
        }
        let c = ctx.count;
        self.finish_store(&ctx, c);
        c
    }

    fn cond(&mut self, env: &mut Env, ctx: &Ctx, t: &[String]) -> (bool, i32, usize) {
        let g = |k: usize| t.get(k).cloned().unwrap_or_default();
        match g(0).as_str() {
            "entity" => {
                let n = self.select(env, ctx, &g(1)).len() as i32;
                (n > 0, n, 2)
            }
            "score" => {
                let hs = self.holders(env, ctx, &g(1));
                let obj = g(2);
                let Some(h) = hs.first() else { return (false, 0, 5) };
                let Some(a) = self.score(&obj, h) else { return (false, 0, if g(3) == "matches" { 5 } else { 6 }) };
                if g(3) == "matches" {
                    return (in_range(range(&g(4)), a as f64), 1, 5);
                }
                let hs2 = self.holders(env, ctx, &g(4));
                let obj2 = g(5);
                let Some(b) = hs2.first().and_then(|h2| self.score(&obj2, h2)) else { return (false, 0, 6) };
                let ok = match g(3).as_str() {
                    "<" => a < b,
                    "<=" => a <= b,
                    "=" => a == b,
                    ">=" => a >= b,
                    ">" => a > b,
                    _ => false,
                };
                (ok, 1, 6)
            }
            "block" => {
                let (x, y, z) = self.block_pos(&t[1.min(t.len())..], ctx);
                let id = env.world.get(x, y, z);
                (self.block_matches(&g(4), id), 1, 5)
            }
            "blocks" => (false, 0, 11),
            "predicate" => {
                let ok = match ctx.ent {
                    Some(r) => self.predicate(env, r, &g(1)),
                    None => false,
                };
                (ok, 1, 2)
            }
            "data" => {
                let kind = g(1);
                let v = match kind.as_str() {
                    "entity" => self.select(env, ctx, &g(2)).first().and_then(|r| self.nbt_get(env, *r, &g(3))),
                    "storage" => self.storage_get(&g(2), &g(3)),
                    _ => None,
                };
                (v.is_some(), v.is_some() as i32, if kind == "block" { 6 } else { 4 })
            }
            "items" => {
                let kind = g(1);
                let sel = g(2);
                let slot = g(3);
                let item = g(4);
                let used = 5;
                if kind != "entity" {
                    return (false, 0, used);
                }
                let refs = self.select(env, ctx, &sel);
                let ok = refs.iter().any(|r| match r {
                    Ref::P(id) => slot == "armor.chest" && item.contains("elytra") && self.pelytra.contains(id),
                    _ => false,
                });
                (ok, ok as i32, used)
            }
            "dimension" | "biome" => (true, 1, if g(0) == "biome" { 5 } else { 2 }),
            "loaded" => (true, 1, 4),
            _ => (false, 0, 1),
        }
    }

    pub fn storage_get(&self, id: &str, path: &str) -> Option<Value> {
        let root = self.storage.get(id.trim_start_matches("minecraft:"))?;
        path_get(root, path).cloned()
    }

    pub fn entity_nbt(&self, env: &Env, r: Ref) -> Option<Value> {
        match r {
            Ref::E(id) => self.ent(id).map(|e| {
                let mut v = e.nbt.clone();
                if let Some(o) = v.as_object_mut() {
                    o.insert("Pos".into(), json!([e.pos.0, e.pos.1, e.pos.2]));
                    o.insert("Rotation".into(), json!([e.rot.0, e.rot.1]));
                    o.insert("Tags".into(), json!(e.tags.iter().collect::<Vec<_>>()));
                    o.insert("UUID".into(), uuid_ints(&e.uuid));
                }
                v
            }),
            Ref::P(id) => env.players.get(&id).map(|p| {
                let mut nbt = json!({
                    "Pos": [p.pos.x, p.pos.y, p.pos.z],
                    "Rotation": [p.yaw.to_degrees(), p.pitch.to_degrees()],
                    "OnGround": p.on_ground as i32,
                    "Motion": [p.vel.x, p.vel.y, p.vel.z],
                    "UUID": [id as i64, 0, 0, 1],
                    "Tags": self.ptags.get(&id).map(|s| s.iter().cloned().collect::<Vec<_>>()).unwrap_or_default(),
                });
                if let Some(horse) = p.horse.and_then(|id| self.ent(id)) {
                    nbt["RootVehicle"] = json!({ "Entity": { "UUID": uuid_ints(&horse.uuid), "EatingHaystack": 0 } });
                }
                nbt
            }),
        }
    }

    pub fn nbt_get(&self, env: &Env, r: Ref, path: &str) -> Option<Value> {
        let v = self.entity_nbt(env, r)?;
        path_get(&v, path).cloned()
    }

    pub fn text_json(&self, env: &Env, ctx: &Ctx, raw: &str) -> String {
        let v = parse_snbt(raw);
        let mut out = String::new();
        self.comp(env, ctx, &v, &Style::default(), &mut out);
        out
    }

    pub(super) fn comp(&self, env: &Env, ctx: &Ctx, v: &Value, st: &Style, out: &mut String) {
        match v {
            Value::String(s) => {
                out.push_str(&st.prefix());
                out.push_str(s);
            }
            Value::Number(n) => {
                out.push_str(&st.prefix());
                out.push_str(&n.to_string());
            }
            Value::Array(a) => {
                for x in a {
                    self.comp(env, ctx, x, st, out);
                }
            }
            Value::Object(o) => {
                let mut s = st.clone();
                if let Some(c) = o.get("color").and_then(|c| c.as_str()) {
                    s.color = Some(c.to_string());
                }
                let flag = |k: &str| o.get(k).map(|b| b.as_bool().unwrap_or_else(|| b.as_i64().unwrap_or(0) != 0));
                if let Some(b) = flag("bold") {
                    s.bold = b;
                }
                if let Some(b) = flag("italic") {
                    s.italic = b;
                }
                if let Some(b) = flag("underlined") {
                    s.underlined = b;
                }
                if let Some(b) = flag("strikethrough") {
                    s.strike = b;
                }
                if let Some(t) = o.get("text") {
                    match t {
                        Value::String(t) => {
                            out.push_str(&s.prefix());
                            out.push_str(t);
                        }
                        Value::Number(n) => {
                            out.push_str(&s.prefix());
                            out.push_str(&n.to_string());
                        }
                        _ => {}
                    }
                } else if let Some(sc) = o.get("score") {
                    let name = sc.get("name").and_then(|n| n.as_str()).unwrap_or("@s");
                    let obj = sc.get("objective").and_then(|n| n.as_str()).unwrap_or("");
                    let hs = self.holders(env, ctx, name);
                    let val = hs.first().and_then(|h| self.score(obj, h)).unwrap_or(0);
                    out.push_str(&s.prefix());
                    out.push_str(&val.to_string());
                } else if let Some(sel) = o.get("selector").and_then(|n| n.as_str()) {
                    let names: Vec<String> = self
                        .select(env, ctx, sel)
                        .into_iter()
                        .map(|r| match r {
                            Ref::P(id) => env.players.get(&id).map(|p| p.name.clone()).unwrap_or_default(),
                            Ref::E(id) => self.ent(id).and_then(|e| e.name.clone()).unwrap_or_default(),
                        })
                        .collect();
                    out.push_str(&s.prefix());
                    out.push_str(&names.join(", "));
                } else if let Some(tr) = o.get("translate").and_then(|n| n.as_str()) {
                    out.push_str(&s.prefix());
                    out.push_str(tr);
                } else if let Some(n) = o.get("nbt").and_then(|n| n.as_str()) {
                    let val = match (o.get("storage").and_then(|x| x.as_str()), o.get("entity").and_then(|x| x.as_str())) {
                        (Some(st2), _) => self.storage_get(st2, n),
                        (_, Some(e)) => self.select(env, ctx, e).first().and_then(|r| self.nbt_get(env, *r, n)),
                        _ => None,
                    };
                    if let Some(val) = val {
                        out.push_str(&s.prefix());
                        match val {
                            Value::String(x) => out.push_str(&x),
                            other => out.push_str(&other.to_string()),
                        }
                    }
                }
                if let Some(extra) = o.get("extra") {
                    self.comp(env, ctx, extra, &s, out);
                }
            }
            _ => {}
        }
    }

    pub fn tp_player(&mut self, env: &mut Env, id: u64, pos: (f64, f64, f64), rot: Option<(f64, f64)>) {
        let Some(p) = env.players.get_mut(&id) else { return };
        p.movement_epoch = p.movement_epoch.wrapping_add(1);
        p.minecart = None;
        p.horse = None;
        p.swimming = false;
        p.pos.x = pos.0;
        p.pos.y = pos.1;
        p.pos.z = pos.2;
        p.fall_distance = 0.0;
        p.prev = p.pos;
        p.vel.x = 0.0;
        p.vel.y = 0.0;
        p.vel.z = 0.0;
        p.on_ground = false;
        if let Some((yaw, pitch)) = rot {
            p.yaw = yaw.to_radians();
            p.pitch = pitch.to_radians();
            p.prev_yaw = p.yaw;
            p.prev_pitch = p.pitch;
        }
        let (yaw, pitch) = (p.yaw, p.pitch);
        env.events.push(ev("pk_tp", Some(id), json!({ "x": pos.0, "y": pos.1, "z": pos.2, "yaw": yaw, "pitch": pitch, "rotate": rot.is_some() })));
    }

    pub fn load(&mut self, env: &mut Env) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        self.budget = 200000;
        let ctx = Ctx::at((0.0, 0.0, 0.0));
        for f in self.load_funcs.clone() {
            self.call(env, &f, &ctx);
        }
    }

    pub fn run_tick(&mut self, env: &mut Env) {
        self.load(env);
        self.tick += 1;
        self.budget = 65536;
        let due: Vec<String> = {
            let t = self.tick;
            let mut d = Vec::new();
            self.schedule.retain(|(at, f)| {
                if *at <= t {
                    d.push(f.clone());
                    false
                } else {
                    true
                }
            });
            d
        };
        let ctx = Ctx::at((0.0, 0.0, 0.0));
        for f in due {
            self.call(env, &f, &ctx);
        }
        for f in self.tick_funcs.clone() {
            self.call(env, &f, &ctx);
        }
        self.step_entities(env);
        self.step_horses(env);
        self.step_track_carts(env);
        self.step_triggers(env);
    }

    fn step_entities(&mut self, env: &mut Env) {
        let mut moved = Vec::new();
        for e in self.ents.iter_mut() {
            if matches!(e.kind.as_str(), "marker" | "block_display" | "text_display" | "item_display" | "interaction" | "item_frame" | "glow_item_frame" | "painting" | "armor_stand" | "horse") {
                continue;
            }
            let m: Vec<f64> = e.nbt.get("Motion").and_then(|m| m.as_array()).map(|a| a.iter().map(|n| n.as_f64().unwrap_or(0.0)).collect()).unwrap_or_default();
            if m.len() == 3 && (m[0] != 0.0 || m[1] != 0.0 || m[2] != 0.0) {
                e.pos.0 += m[0];
                e.pos.1 += m[1];
                e.pos.2 += m[2];
                e.dirty = true;
                moved.push(e.id);
            }
        }
        let _ = (moved, env);
    }
}

fn face(from: (f64, f64, f64), to: (f64, f64, f64)) -> (f64, f64) {
    let (dx, dy, dz) = (to.0 - from.0, to.1 - from.1, to.2 - from.2);
    let h = (dx * dx + dz * dz).sqrt();
    ((-dx).atan2(dz).to_degrees(), (-dy).atan2(h).to_degrees())
}

pub fn uuid_ints(s: &str) -> Value {
    let h: String = s.chars().filter(|c| *c != '-').collect();
    if h.len() != 32 {
        return json!([0, 0, 0, 0]);
    }
    let n = |a: usize| u32::from_str_radix(&h[a..a + 8], 16).unwrap_or(0) as i32;
    json!([n(0), n(8), n(16), n(24)])
}

pub fn path_get<'a>(v: &'a Value, path: &str) -> Option<&'a Value> {
    let mut cur = v;
    let mut rest = path.trim();
    while !rest.is_empty() {
        if let Some(r) = rest.strip_prefix('.') {
            rest = r;
            continue;
        }
        if let Some(r) = rest.strip_prefix('[') {
            let end = r.find(']')?;
            let idx: usize = r[..end].trim().parse().ok()?;
            cur = cur.as_array()?.get(idx)?;
            rest = &r[end + 1..];
            continue;
        }
        let end = rest.find(|c| c == '.' || c == '[').unwrap_or(rest.len());
        cur = cur.get(&rest[..end])?;
        rest = &rest[end..];
    }
    Some(cur)
}
