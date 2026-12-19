use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};

use crate::game::{GameEvent, Player};
use crate::world::World;

mod cmds;
mod exec;
mod minecart;
mod horse;
mod redstone;

#[derive(Clone)]
pub struct CmdBlock {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub command: String,
    pub auto: bool,
    pub triggers: Vec<(i32, i32, i32)>,
}

impl CmdBlock {
    fn pos(&self) -> (i32, i32, i32) { (self.x, self.y, self.z) }
}

pub fn parse_snbt(s: &str) -> Value {
    let b: Vec<char> = s.chars().collect();
    let mut i = 0;
    parse_val(&b, &mut i)
}

fn skip_ws(b: &[char], i: &mut usize) {
    while *i < b.len() && b[*i].is_whitespace() {
        *i += 1;
    }
}

fn parse_quoted(b: &[char], i: &mut usize) -> String {
    let q = b[*i];
    *i += 1;
    let mut s = String::new();
    while *i < b.len() && b[*i] != q {
        if b[*i] == '\\' && *i + 1 < b.len() {
            *i += 1;
        }
        s.push(b[*i]);
        *i += 1;
    }
    *i += 1;
    s
}

fn parse_key(b: &[char], i: &mut usize) -> String {
    skip_ws(b, i);
    if *i < b.len() && (b[*i] == '"' || b[*i] == '\'') {
        return parse_quoted(b, i);
    }
    let st = *i;
    while *i < b.len() && b[*i] != ':' && b[*i] != '}' && b[*i] != ',' {
        *i += 1;
    }
    b[st..*i].iter().collect::<String>().trim().to_string()
}

fn parse_bare(w: &str) -> Value {
    match w {
        "true" => return Value::Bool(true),
        "false" => return Value::Bool(false),
        _ => {}
    }
    if let Ok(n) = w.parse::<i64>() {
        return Value::from(n);
    }
    if let Ok(n) = w.parse::<f64>() {
        return Value::from(n);
    }
    if w.len() > 1 {
        let (head, tail) = w.split_at(w.len() - 1);
        if matches!(tail, "b" | "B" | "s" | "S" | "l" | "L") {
            if let Ok(n) = head.parse::<i64>() {
                return Value::from(n);
            }
        }
        if matches!(tail, "f" | "F" | "d" | "D") {
            if let Ok(n) = head.parse::<f64>() {
                return Value::from(n);
            }
        }
    }
    Value::String(w.to_string())
}

fn parse_val(b: &[char], i: &mut usize) -> Value {
    skip_ws(b, i);
    if *i >= b.len() {
        return Value::Null;
    }
    match b[*i] {
        '{' => {
            *i += 1;
            let mut m = Map::new();
            loop {
                skip_ws(b, i);
                if *i >= b.len() {
                    break;
                }
                if b[*i] == '}' {
                    *i += 1;
                    break;
                }
                if b[*i] == ',' {
                    *i += 1;
                    continue;
                }
                let k = parse_key(b, i);
                skip_ws(b, i);
                if *i < b.len() && b[*i] == ':' {
                    *i += 1;
                }
                let v = parse_val(b, i);
                m.insert(k, v);
            }
            Value::Object(m)
        }
        '[' => {
            *i += 1;
            skip_ws(b, i);
            if *i + 1 < b.len() && matches!(b[*i], 'I' | 'B' | 'L') && b[*i + 1] == ';' {
                *i += 2;
            }
            let mut a = Vec::new();
            loop {
                skip_ws(b, i);
                if *i >= b.len() {
                    break;
                }
                if b[*i] == ']' {
                    *i += 1;
                    break;
                }
                if b[*i] == ',' {
                    *i += 1;
                    continue;
                }
                a.push(parse_val(b, i));
            }
            Value::Array(a)
        }
        '"' | '\'' => Value::String(parse_quoted(b, i)),
        _ => {
            let st = *i;
            while *i < b.len() && !matches!(b[*i], ',' | '}' | ']' | ':') && !b[*i].is_whitespace() {
                *i += 1;
            }
            let w: String = b[st..*i].iter().collect();
            parse_bare(&w)
        }
    }
}

pub fn text_of(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(p) = rest.find("text") {
        let after = &rest[p + 4..];
        let t = after.trim_start_matches(|c: char| c == '"' || c == '\'');
        let t = t.trim_start();
        if let Some(t) = t.strip_prefix(':') {
            let t = t.trim_start();
            if t.starts_with('"') || t.starts_with('\'') {
                let q = t.chars().next().unwrap();
                let body = &t[1..];
                if let Some(e) = body.find(q) {
                    out.push_str(&body[..e]);
                    rest = &body[e..];
                    continue;
                }
            }
        }
        rest = after;
    }
    if out.is_empty() && (s.starts_with('"') || s.starts_with('\'')) {
        return s.trim_matches(|c| c == '"' || c == '\'').to_string();
    }
    out
}

pub fn split_top(s: &str, sep: char) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut depth = 0i32;
    let mut q: Option<char> = None;
    for c in s.chars() {
        if let Some(qc) = q {
            cur.push(c);
            if c == qc {
                q = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => {
                q = Some(c);
                cur.push(c);
            }
            '{' | '[' => {
                depth += 1;
                cur.push(c);
            }
            '}' | ']' => {
                depth -= 1;
                cur.push(c);
            }
            c if c == sep && depth == 0 => {
                out.push(std::mem::take(&mut cur));
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub fn tokens(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut depth = 0i32;
    let mut q: Option<char> = None;
    for c in s.chars() {
        if let Some(qc) = q {
            cur.push(c);
            if c == qc {
                q = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => {
                q = Some(c);
                cur.push(c);
            }
            '{' | '[' => {
                depth += 1;
                cur.push(c);
            }
            '}' | ']' => {
                depth -= 1;
                cur.push(c);
            }
            c if c.is_whitespace() && depth == 0 => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub fn range(s: &str) -> (Option<f64>, Option<f64>) {
    let s = s.trim();
    if let Some((a, b)) = s.split_once("..") {
        (a.parse().ok(), b.parse().ok())
    } else {
        let n = s.parse::<f64>().ok();
        (n, n)
    }
}

pub fn in_range(r: (Option<f64>, Option<f64>), v: f64) -> bool {
    r.0.map_or(true, |a| v >= a) && r.1.map_or(true, |b| v <= b)
}

fn strip_ns(s: &str) -> &str {
    s.strip_prefix("minecraft:").unwrap_or(s)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ref {
    P(u64),
    E(u64),
}

#[derive(Clone)]
pub struct McEntity {
    pub id: u64,
    pub uuid: String,
    pub kind: String,
    pub pos: (f64, f64, f64),
    pub rot: (f64, f64),
    pub tags: HashSet<String>,
    pub name: Option<String>,
    pub nbt: Value,
    pub initial: bool,
    pub dirty: bool,
}

#[derive(Clone)]
struct StoreT {
    result: bool,
    holders: Vec<String>,
    obj: String,
}

#[derive(Clone)]
pub struct Ctx {
    ent: Option<Ref>,
    pos: (f64, f64, f64),
    rot: (f64, f64),
    stores: Vec<StoreT>,
    count: i32,
}

impl Ctx {
    pub fn at(pos: (f64, f64, f64)) -> Ctx {
        Ctx { ent: None, pos, rot: (0.0, 0.0), stores: Vec::new(), count: 1 }
    }
}

pub struct Env<'a> {
    pub players: &'a mut HashMap<u64, Player>,
    pub world: &'a mut World,
    pub events: &'a mut Vec<GameEvent>,
}

struct Cand {
    r: Ref,
    pos: (f64, f64, f64),
    rot: (f64, f64),
    kind: String,
    name: String,
    w: f64,
    h: f64,
}

pub struct Mcf {
    pub funcs: HashMap<String, Vec<String>>,
    pub block_tags: HashMap<String, Vec<String>>,
    pub tick_funcs: Vec<String>,
    pub load_funcs: Vec<String>,
    pub scores: HashMap<String, HashMap<String, i32>>,
    pub ents: Vec<McEntity>,
    pub next_eid: u64,
    pub ptags: HashMap<u64, HashSet<String>>,
    pub pmode: HashMap<u64, String>,
    pub pspawn: HashMap<u64, (f64, f64, f64, f64, f64)>,
    pub pelytra: HashSet<u64>,
    pub schedule: Vec<(i64, String)>,
    pub tick: i64,
    pub loaded: bool,
    pub changes: Vec<(i32, i32, i32, u16)>,
    pub diff: HashMap<(i32, i32, i32), u16>,
    pub orig: Vec<u16>,
    pub removed: Vec<u64>,
    pub palette: Vec<String>,
    exact: HashMap<String, u16>,
    props: Vec<(String, Vec<(String, String)>)>,
    budget: i32,
    ret: Option<i32>,
    pub cmdblocks: Vec<CmdBlock>,
    cmdblock_at: HashMap<(i32, i32, i32), usize>,
    cmdblock_success: Vec<i32>,
    cmdblock_pending: HashMap<usize, bool>,
    latched_plate_doors: HashMap<(i32, i32, i32), Vec<(i32, i32, i32)>>,
    depth: u32,
    args: Option<Value>,
    pub storage: HashMap<String, Value>,
    powered: HashSet<usize>,
    pressed: HashMap<(i32, i32, i32), i64>,
    level_five_redstone: u64,
    level_eleven_redstone: u64,
    level_twenty_two_redstone: u32,
    level_twenty_seven_redstone: u64,
    level_twenty_seven_lamp_redstone: u64,
    track_carts: [Option<minecart::TrackCart>; minecart::ROUTE_COUNT],
    horses: HashMap<u64, horse::HorseState>,
    pressed_plates: HashMap<(i32, i32, i32), i64>,
    rng: u64,
}

fn uuid_str(v: &Value) -> String {
    let a: Vec<i64> = v.as_array().map(|a| a.iter().map(|n| n.as_i64().unwrap_or(0)).collect()).unwrap_or_default();
    if a.len() != 4 {
        return String::new();
    }
    let h: Vec<String> = a.iter().map(|n| format!("{:08x}", (*n as i32) as u32)).collect();
    let s = h.concat();
    format!("{}-{}-{}-{}-{}", &s[0..8], &s[8..12], &s[12..16], &s[16..20], &s[20..32])
}

fn parse_state(spec: &str) -> (String, Vec<(String, String)>) {
    let spec = spec.split('{').next().unwrap_or(spec);
    let (name, rest) = match spec.split_once('[') {
        Some((n, r)) => (n, r.trim_end_matches(']')),
        None => (spec, ""),
    };
    let mut props: Vec<(String, String)> = rest
        .split(',')
        .filter(|s| !s.is_empty())
        .filter_map(|kv| kv.split_once('=').map(|(k, v)| (k.trim().to_string(), v.trim().to_string())))
        .collect();
    props.sort();
    (strip_ns(name.trim()).to_string(), props)
}

impl Mcf {
    pub fn new(packs: &Value, meta: &Value, state: &Value, orig: Vec<u16>) -> Mcf {
        let mut funcs = HashMap::new();
        let mut block_tags = HashMap::new();
        let mut tick_funcs = Vec::new();
        let mut load_funcs = Vec::new();
        if let Some(obj) = packs.as_object() {
            let mut files: Vec<_> = obj.iter().collect();
            if let Some(enabled) = meta["enabledDatapacks"].as_array() {
                let ranks: HashMap<_, _> = enabled.iter().filter_map(Value::as_str)
                    .enumerate().map(|(i, name)| (name, i)).collect();
                let rank = |path: &str| path.split_once('/').and_then(|(pack, _)| ranks.get(pack)).copied();
                files.retain(|(path, _)| rank(path).is_some());
                files.sort_by_key(|(path, _)| rank(path));
            }
            for (path, content) in files {
                let text = content.as_str().unwrap_or("");
                if let Some(rest) = path.split("/data/").nth(1) {
                    let (ns, tail) = rest.split_once('/').unwrap_or(("", rest));
                    if let Some(f) = tail.strip_prefix("function/").and_then(|f| f.strip_suffix(".mcfunction")) {
                        let lines: Vec<String> = text
                            .lines()
                            .map(|l| l.trim().to_string())
                            .filter(|l| !l.is_empty() && !l.starts_with('#'))
                            .collect();
                        funcs.insert(format!("{}:{}", ns, f), lines);
                    } else if let Some(f) = tail.strip_prefix("tags/block/").and_then(|f| f.strip_suffix(".json")) {
                        let v: Value = serde_json::from_str(text).unwrap_or(Value::Null);
                        let vals: Vec<String> = v["values"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect()).unwrap_or_default();
                        block_tags.insert(format!("{}:{}", ns, f), vals);
                    } else if ns == "minecraft" && (tail == "tags/function/tick.json" || tail == "tags/function/load.json") {
                        let v: Value = serde_json::from_str(text).unwrap_or(Value::Null);
                        let funcs = if tail.contains("tick") { &mut tick_funcs } else { &mut load_funcs };
                        if v["replace"] == true { funcs.clear(); }
                        for entry in v["values"].as_array().into_iter().flatten() {
                            if let Some(name) = entry.as_str().or_else(|| entry["id"].as_str()) {
                                let name = name.to_owned();
                                if !funcs.contains(&name) { funcs.push(name); }
                            }
                        }
                    }
                }
            }
        }
        let palette: Vec<String> = meta["palette"].as_array().map(|a| a.iter().map(|s| s.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default();
        let mut exact = HashMap::new();
        let mut props = Vec::new();
        for (i, s) in palette.iter().enumerate() {
            let (n, p) = parse_state(s);
            let key = format!("{}{}", n, if p.is_empty() { String::new() } else { format!("[{}]", p.iter().map(|(k, v)| format!("{}={}", k, v)).collect::<Vec<_>>().join(",")) });
            exact.entry(key).or_insert(i as u16);
            props.push((n, p));
        }
        let mut scores: HashMap<String, HashMap<String, i32>> = HashMap::new();
        if let Some(o) = state["scores"].as_object() {
            for (obj, m) in o {
                let e = scores.entry(obj.clone()).or_default();
                if let Some(mm) = m.as_object() {
                    for (h, v) in mm {
                        e.insert(h.clone(), v.as_i64().unwrap_or(0) as i32);
                    }
                }
            }
        }
        let mut ents = Vec::new();
        let mut next_eid = 1u64;
        if let Some(a) = meta["entities"].as_array() {
            for e in a {
                let kind = strip_ns(e["id"].as_str().unwrap_or("")).to_string();
                let pos = e["Pos"].as_array().map(|p| (p[0].as_f64().unwrap_or(0.0), p[1].as_f64().unwrap_or(0.0), p[2].as_f64().unwrap_or(0.0))).unwrap_or((0.0, 0.0, 0.0));
                let rot = e["Rotation"].as_array().map(|p| (p[0].as_f64().unwrap_or(0.0), p[1].as_f64().unwrap_or(0.0))).unwrap_or((0.0, 0.0));
                let tags = e["Tags"].as_array().map(|a| a.iter().filter_map(|t| t.as_str().map(|s| s.to_string())).collect()).unwrap_or_default();
                let name = match &e["CustomName"] {
                    Value::String(s) => Some(text_of(s).trim().to_string()).filter(|s| !s.is_empty()).or(Some(s.clone())),
                    Value::Object(o) => o.get("text").and_then(|t| t.as_str()).map(|s| s.to_string()),
                    _ => None,
                };
                ents.push(McEntity { id: next_eid, uuid: uuid_str(&e["UUID"]), kind, pos, rot, tags, name, nbt: e.clone(), initial: true, dirty: false });
                next_eid += 1;
            }
        }
        let mut cmdblocks = Vec::new();
        if let Some(a) = state["cmdblocks"].as_array() {
            for c in a {
                let n = |v: &Value| v.as_i64().unwrap_or(0) as i32;
                cmdblocks.push(CmdBlock {
                    x: n(&c["x"]),
                    y: n(&c["y"]),
                    z: n(&c["z"]),
                    command: c["c"].as_str().unwrap_or("").trim_start_matches('/').to_string(),
                    auto: c["auto"].as_i64().unwrap_or(0) == 1,
                    triggers: c["triggers"].as_array().map(|a| a.iter().map(|t| (n(&t[0]), n(&t[1]), n(&t[2]))).collect()).unwrap_or_default(),
                });
            }
        }
        let mut cmdblock_at: HashMap<_, _> = cmdblocks.iter().enumerate().map(|(i, c)| (c.pos(), i)).collect();
        for block in meta["blockEntities"].as_array().into_iter().flatten() {
            if block["id"].as_str() != Some("minecraft:command_block") { continue; }
            let (Some(x), Some(y), Some(z)) = (block["x"].as_i64(), block["y"].as_i64(), block["z"].as_i64()) else { continue };
            let pos = (x as i32, y as i32, z as i32);
            if cmdblock_at.contains_key(&pos) { continue; }
            cmdblock_at.insert(pos, cmdblocks.len());
            cmdblocks.push(CmdBlock {
                x: pos.0, y: pos.1, z: pos.2,
                command: block["Command"].as_str().unwrap_or("").trim_start_matches('/').to_string(),
                auto: block["auto"].as_i64() == Some(1) || block["auto"].as_bool() == Some(true),
                triggers: Vec::new(),
            });
        }
        let cmdblock_success = vec![0; cmdblocks.len()];
        let mut latched_plate_doors: HashMap<_, Vec<_>> = HashMap::new();
        let position = |value: &Value| -> Option<(i32, i32, i32)> {
            let [x, y, z] = value.as_array()?.as_slice() else { return None };
            Some((x.as_i64()?.try_into().ok()?, y.as_i64()?.try_into().ok()?, z.as_i64()?.try_into().ok()?))
        };
        for link in meta["latchedPlateDoors"].as_array().into_iter().flatten() {
            if let (Some(plate), Some(door)) = (position(&link["plate"]), position(&link["door"])) {
                latched_plate_doors.entry(plate).or_default().push(door);
            }
        }
        let mut storage = HashMap::new();
        if let Some(o) = state["storage"].as_object() {
            for (k, v) in o {
                for ns in ["time", "main", "minecraft"] {
                    storage.insert(format!("{}:{}", ns, k), v.clone());
                }
                storage.insert(k.clone(), v.clone());
            }
        }
        let schedule = state["scheduled"]["events"]
            .as_array()
            .map(|a| a.iter().filter_map(|e| e["callback"]["id"].as_str()).filter(|f| funcs.contains_key(*f)).map(|f| (1i64, f.to_string())).collect())
            .unwrap_or_default();
        let horses = ents.iter().filter(|e| e.kind == "horse")
            .map(|e| (e.id, horse::HorseState::new(e.clone()))).collect();
        Mcf {
            funcs,
            block_tags,
            tick_funcs,
            load_funcs,
            scores,
            ents,
            next_eid,
            ptags: HashMap::new(),
            pmode: HashMap::new(),
            pspawn: HashMap::new(),
            pelytra: HashSet::new(),
            schedule,
            depth: 0,
            args: None,
            storage,
            powered: HashSet::new(),
            pressed: HashMap::new(),
            level_five_redstone: 0,
            level_eleven_redstone: 0,
            level_twenty_two_redstone: 0,
            level_twenty_seven_redstone: 0,
            level_twenty_seven_lamp_redstone: 0,
            track_carts: std::array::from_fn(|_| None),
            horses,
            tick: 0,
            loaded: false,
            changes: Vec::new(),
            diff: HashMap::new(),
            orig,
            removed: Vec::new(),
            palette,
            exact,
            props,
            budget: 0,
            ret: None,
            cmdblocks,
            cmdblock_at,
            cmdblock_success,
            cmdblock_pending: HashMap::new(),
            latched_plate_doors,
            rng: 0x9E3779B97F4A7C15,
            pressed_plates: HashMap::new(),
        }
    }

    fn rand(&mut self) -> f64 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn block_id(&self, spec: &str) -> Option<u16> {
        let (n, p) = parse_state(spec);
        if n == "air" || n == "cave_air" || n == "void_air" {
            return Some(0);
        }
        let key = format!("{}{}", n, if p.is_empty() { String::new() } else { format!("[{}]", p.iter().map(|(k, v)| format!("{}={}", k, v)).collect::<Vec<_>>().join(",")) });
        if let Some(i) = self.exact.get(&key) {
            return Some(*i);
        }
        let mut first = None;
        for (i, (pn, pp)) in self.props.iter().enumerate() {
            if *pn != n {
                continue;
            }
            if first.is_none() {
                first = Some(i as u16);
            }
            if p.iter().all(|kv| pp.contains(kv)) {
                return Some(i as u16);
            }
        }
        first
    }

    fn tag_names(&self, tag: &str, out: &mut HashSet<String>, depth: u32) {
        if depth > 6 {
            return;
        }
        let t = tag.trim_start_matches('#');
        if let Some(v) = self.block_tags.get(t) {
            for x in v {
                if let Some(sub) = x.strip_prefix('#') {
                    self.tag_names(sub, out, depth + 1);
                } else {
                    out.insert(strip_ns(x).to_string());
                }
            }
        }
    }

    fn block_matches(&self, spec: &str, id: u16) -> bool {
        let (n, p) = parse_state(spec.trim_start_matches('#'));
        let Some((bn, bp)) = self.props.get(id as usize) else { return false };
        let name_ok = if spec.starts_with('#') {
            let mut set = HashSet::new();
            self.tag_names(&format!("{}", spec.split('[').next().unwrap_or("").trim_start_matches('#').trim_start_matches("minecraft:")), &mut set, 0);
            if set.is_empty() {
                self.tag_names(spec.split('[').next().unwrap_or("").trim_start_matches('#'), &mut set, 0);
            }
            set.contains(bn) || (n == "buttons" && bn.ends_with("_button"))
        } else {
            n == *bn
        };
        let unset_plate = bn.ends_with("_pressure_plate") && !bp.iter().any(|kv| kv.0 == "powered");
        name_ok && p.iter().all(|kv| bp.contains(kv) || (unset_plate && kv.0 == "powered" && kv.1 == "false"))
    }

    pub fn set_block(&mut self, env: &mut Env, x: i32, y: i32, z: i32, id: u16) {
        if !env.world.in_bounds(x, y, z) {
            return;
        }
        if env.world.get(x, y, z) == id {
            return;
        }
        env.world.set(x, y, z, id);
        self.changes.push((x, y, z, id));
        let o = self.orig_at(env.world, x, y, z);
        if o == id {
            self.diff.remove(&(x, y, z));
        } else {
            self.diff.insert((x, y, z), id);
        }
    }

    fn orig_at(&self, w: &World, x: i32, y: i32, z: i32) -> u16 {
        let ix = x + w.ox;
        let iy = y + w.oy;
        let iz = z + w.oz;
        let i = ((iy * w.sz + iz) * w.sx + ix) as usize;
        self.orig.get(i).copied().unwrap_or(0)
    }

    pub fn score(&self, obj: &str, holder: &str) -> Option<i32> {
        self.scores.get(obj).and_then(|m| m.get(holder)).copied()
    }

    pub fn set_score(&mut self, obj: &str, holder: &str, v: i32) {
        self.scores.entry(obj.to_string()).or_default().insert(holder.to_string(), v);
    }

    fn ent(&self, id: u64) -> Option<&McEntity> {
        self.ents.iter().find(|e| e.id == id)
    }

    fn ent_mut(&mut self, id: u64) -> Option<&mut McEntity> {
        self.ents.iter_mut().find(|e| e.id == id)
    }

    fn holder_of(&self, env: &Env, r: Ref) -> String {
        match r {
            Ref::P(id) => env.players.get(&id).map(|p| p.name.clone()).unwrap_or_default(),
            Ref::E(id) => self.ent(id).map(|e| e.uuid.clone()).unwrap_or_default(),
        }
    }

    fn has_tag(&self, r: Ref, t: &str) -> bool {
        match r {
            Ref::P(id) => self.ptags.get(&id).map_or(false, |s| s.contains(t)),
            Ref::E(id) => self.ent(id).map_or(false, |e| e.tags.contains(t)),
        }
    }

    fn tag_count(&self, r: Ref) -> usize {
        match r {
            Ref::P(id) => self.ptags.get(&id).map_or(0, |s| s.len()),
            Ref::E(id) => self.ent(id).map_or(0, |e| e.tags.len()),
        }
    }

    pub fn spawn_of(&self, id: u64) -> Option<(f64, f64, f64, f64, f64)> {
        self.pspawn.get(&id).copied()
    }

    pub fn player_left(&mut self, id: u64, name: &str) {
        for scores in self.scores.values_mut() {
            scores.remove(name);
        }
        self.ptags.remove(&id);
        self.pmode.remove(&id);
        self.pspawn.remove(&id);
        self.pelytra.remove(&id);
    }

    fn pos_rot(&self, env: &Env, r: Ref) -> Option<((f64, f64, f64), (f64, f64))> {
        match r {
            Ref::P(id) => env.players.get(&id).map(|p| ((p.pos.x, p.pos.y, p.pos.z), (p.yaw.to_degrees(), p.pitch.to_degrees()))),
            Ref::E(id) => self.ent(id).map(|e| (e.pos, e.rot)),
        }
    }

    fn candidates(&self, env: &Env, kind: char, ctx: &Ctx) -> Vec<Cand> {
        let mut out = Vec::new();
        let want_p = !matches!(kind, 'e' | 'n' | 's');
        let want_e = matches!(kind, 'e' | 'n');
        if kind == 's' {
            if let Some(r) = ctx.ent {
                if let Some((pos, rot)) = self.pos_rot(env, r) {
                    let (kd, name, w, h) = match r {
                        Ref::P(id) => ("player".to_string(), env.players.get(&id).map(|p| p.name.clone()).unwrap_or_default(), 0.6, 1.8),
                        Ref::E(id) => {
                            let e = self.ent(id).unwrap();
                            (e.kind.clone(), e.name.clone().unwrap_or_default(), ent_w(&e.kind), ent_h(&e.kind))
                        }
                    };
                    out.push(Cand { r, pos, rot, kind: kd, name, w, h });
                }
            }
            return out;
        }
        let _ = want_p;
        for p in env.players.values() {
            if p.parkour && !p.spectator {
                out.push(Cand { r: Ref::P(p.id), pos: (p.pos.x, p.pos.y, p.pos.z), rot: (p.yaw.to_degrees(), p.pitch.to_degrees()), kind: "player".to_string(), name: p.name.clone(), w: 0.6, h: 1.8 });
            }
        }
        if want_e {
            for e in &self.ents {
                out.push(Cand { r: Ref::E(e.id), pos: e.pos, rot: e.rot, kind: e.kind.clone(), name: e.name.clone().unwrap_or_default(), w: ent_w(&e.kind), h: ent_h(&e.kind) });
            }
        }
        out
    }

    fn select(&self, env: &Env, ctx: &Ctx, s: &str) -> Vec<Ref> {
        let s = s.trim();
        if !s.starts_with('@') {
            for p in env.players.values() {
                if p.parkour && !p.spectator && p.name == s {
                    return vec![Ref::P(p.id)];
                }
            }
            if let Some(e) = self.ents.iter().find(|e| e.uuid == s) {
                return vec![Ref::E(e.id)];
            }
            return Vec::new();
        }
        let kind = s.chars().nth(1).unwrap_or('s');
        let args: Vec<(String, String)> = match s.find('[') {
            Some(i) => split_top(s[i + 1..].trim_end_matches(']'), ',')
                .into_iter()
                .filter_map(|a| a.split_once('=').map(|(k, v)| (k.trim().to_string(), v.trim().to_string())))
                .collect(),
            None => Vec::new(),
        };
        let mut cands = self.candidates(env, kind, ctx);
        let arg = |k: &str| args.iter().find(|(a, _)| a == k).map(|(_, v)| v.as_str());
        let ox = arg("x").and_then(|v| v.parse().ok()).unwrap_or(ctx.pos.0);
        let oy = arg("y").and_then(|v| v.parse().ok()).unwrap_or(ctx.pos.1);
        let oz = arg("z").and_then(|v| v.parse().ok()).unwrap_or(ctx.pos.2);
        let has_vol = arg("dx").is_some() || arg("dy").is_some() || arg("dz").is_some();
        let (dx, dy, dz) = (
            arg("dx").and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0),
            arg("dy").and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0),
            arg("dz").and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0),
        );
        let vol = (
            ox + dx.min(0.0),
            oy + dy.min(0.0),
            oz + dz.min(0.0),
            ox + if dx >= 0.0 { dx + 1.0 } else { 1.0 },
            oy + if dy >= 0.0 { dy + 1.0 } else { 1.0 },
            oz + if dz >= 0.0 { dz + 1.0 } else { 1.0 },
        );
        for (k, v) in &args {
            let neg = v.starts_with('!');
            let val = v.trim_start_matches('!');
            match k.as_str() {
                "type" => {
                    let want = strip_ns(val.trim_matches('"')).to_string();
                    cands.retain(|c| (c.kind == want) != neg);
                }
                "name" => {
                    let want = val.trim_matches('"').to_string();
                    cands.retain(|c| (c.name == want) != neg);
                }
                "tag" => {
                    let tag = val.to_string();
                    cands.retain(|c| {
                        let has = if tag.is_empty() { self.tag_count(c.r) > 0 } else { self.has_tag(c.r, &tag) };
                        has != neg
                    });
                }
                "scores" => {
                    let inner = v.trim().trim_start_matches('{').trim_end_matches('}');
                    let conds: Vec<(String, (Option<f64>, Option<f64>))> = split_top(inner, ',')
                        .into_iter()
                        .filter_map(|c| c.split_once('=').map(|(a, b)| (a.trim().to_string(), range(b))))
                        .collect();
                    cands.retain(|c| {
                        let h = self.holder_of(env, c.r);
                        conds.iter().all(|(o, r)| self.score(o, &h).map_or(false, |sv| in_range(*r, sv as f64)))
                    });
                }
                "gamemode" => {
                    let want = val.to_string();
                    cands.retain(|c| match c.r {
                        Ref::P(id) => (self.pmode.get(&id).map(|s| s.as_str()).unwrap_or("adventure") == want) != neg,
                        _ => false,
                    });
                }
                "distance" => {
                    let r = range(val);
                    cands.retain(|c| {
                        let d = ((c.pos.0 - ox).powi(2) + (c.pos.1 - oy).powi(2) + (c.pos.2 - oz).powi(2)).sqrt();
                        in_range(r, d)
                    });
                }
                "x_rotation" => {
                    let r = range(val);
                    cands.retain(|c| in_range(r, c.rot.1));
                }
                "y_rotation" => {
                    let r = range(val);
                    cands.retain(|c| {
                        let mut y = c.rot.0 % 360.0;
                        if y >= 180.0 {
                            y -= 360.0;
                        }
                        if y < -180.0 {
                            y += 360.0;
                        }
                        in_range(r, y)
                    });
                }
                "predicate" => {
                    let name = val.to_string();
                    cands.retain(|c| self.predicate(env, c.r, &name) != neg);
                }
                "nbt" => {
                    let want = parse_snbt(v);
                    cands.retain(|c| self.nbt_match(env, c.r, &want));
                }
                _ => {}
            }
        }
        if has_vol {
            cands.retain(|c| {
                let hw = c.w / 2.0;
                c.pos.0 + hw > vol.0 && c.pos.0 - hw < vol.3 && c.pos.1 + c.h > vol.1 && c.pos.1 < vol.4 && c.pos.2 + hw > vol.2 && c.pos.2 - hw < vol.5
            });
        }
        let dist = |c: &Cand| (c.pos.0 - ox).powi(2) + (c.pos.1 - oy).powi(2) + (c.pos.2 - oz).powi(2);
        let sort = arg("sort").unwrap_or(match kind {
            'p' | 'n' => "nearest",
            'r' => "random",
            _ => "arbitrary",
        });
        match sort {
            "nearest" => cands.sort_by(|a, b| dist(a).partial_cmp(&dist(b)).unwrap_or(std::cmp::Ordering::Equal)),
            "furthest" => cands.sort_by(|a, b| dist(b).partial_cmp(&dist(a)).unwrap_or(std::cmp::Ordering::Equal)),
            "random" => {
                let n = cands.len();
                if n > 1 {
                    let k = ((env.players.len() as f64 * 7.0 + ox + oz + n as f64) as usize ^ self.tick as usize) % n;
                    cands.swap(0, k);
                }
            }
            _ => {}
        }
        let limit = arg("limit").and_then(|v| v.parse::<usize>().ok()).unwrap_or(if matches!(kind, 'p' | 'r' | 'n' | 's') { 1 } else { usize::MAX });
        cands.into_iter().take(limit).map(|c| c.r).collect()
    }

    fn nbt_match(&self, env: &Env, r: Ref, want: &Value) -> bool {
        let Some(o) = want.as_object() else { return true };
        for (k, v) in o {
            match (k.as_str(), r) {
                ("OnGround", Ref::P(id)) => {
                    let g = env.players.get(&id).map_or(false, |p| p.on_ground);
                    if (v.as_i64().unwrap_or(0) != 0) != g {
                        return false;
                    }
                }
                (_, Ref::E(id)) => {
                    if let Some(e) = self.ent(id) {
                        if let Some(have) = e.nbt.get(k) {
                            if have != v && !(have.is_number() && v.is_number() && have.as_f64() == v.as_f64()) {
                                return false;
                            }
                        } else {
                            return false;
                        }
                    }
                }
                _ => {}
            }
        }
        true
    }

    fn predicate(&self, env: &Env, r: Ref, name: &str) -> bool {
        let n = name.rsplit(':').next().unwrap_or(name);
        match (n, r) {
            ("is_onground", Ref::P(id)) => env.players.get(&id).map_or(false, |p| p.on_ground),
            ("is_sneaking", Ref::P(id)) => env.players.get(&id).map_or(false, |p| p.sneaking),
            ("on_fire", Ref::P(id)) => env.players.get(&id).map_or(false, |p| {
                let (x, y, z) = (p.pos.x.floor() as i32, p.pos.y.floor() as i32, p.pos.z.floor() as i32);
                env.world.flags_at(x, y, z) & 4 != 0 || env.world.flags_at(x, y + 1, z) & 4 != 0
            }),
            ("5_percent", _) => (self.tick * 2654435761 % 100) < 5,
            ("10_percent", _) => (self.tick * 2654435761 % 100) < 10,
            ("20_percent", _) => (self.tick * 2654435761 % 100) < 20,
            _ => false,
        }
    }
}

fn ent_w(kind: &str) -> f64 {
    match kind {
        "marker" | "block_display" | "text_display" | "item_display" | "interaction" | "item" | "painting" | "item_frame" | "glow_item_frame" => 0.0,
        "horse" => 1.4,
        "slime" => 0.52,
        _ => 0.6,
    }
}

fn ent_h(kind: &str) -> f64 {
    match kind {
        "marker" | "block_display" | "text_display" | "item_display" | "interaction" | "item" | "painting" | "item_frame" | "glow_item_frame" => 0.0,
        "horse" => 1.6,
        "slime" => 0.52,
        _ => 1.8,
    }
}
impl Mcf {
    fn ent_json(&self, env: &Env, e: &McEntity) -> Value {
        const KEYS: [&str; 17] = ["transformation", "billboard", "background", "Item", "variant", "VillagerData", "facing", "Facing", "Age", "Variant", "interpolation_duration", "teleport_duration", "line_width", "ItemRotation", "Invisible", "see_through", "alignment"];
        let mut o = Map::new();
        o.insert("id".into(), Value::from(e.id));
        o.insert("kind".into(), Value::from(e.kind.clone()));
        o.insert("pos".into(), serde_json::json!([e.pos.0, e.pos.1, e.pos.2]));
        o.insert("rot".into(), serde_json::json!([e.rot.0, e.rot.1]));
        if let Some(n) = &e.name {
            o.insert("name".into(), Value::from(n.clone()));
        }
        for k in KEYS {
            if let Some(v) = e.nbt.get(k) {
                o.insert(k.into(), v.clone());
            }
        }
        if let Some(t) = e.nbt.get("text") {
            let t = match t {
                Value::String(s) if s.starts_with('{') || s.starts_with('[') || s.starts_with('"') => parse_snbt(s),
                v => v.clone(),
            };
            let mut out = String::new();
            let mut ctx = Ctx::at(e.pos);
            ctx.ent = Some(Ref::E(e.id));
            self.comp(env, &ctx, &t, &Default::default(), &mut out);
            o.insert("text".into(), Value::from(out));
        }
        if let Some(b) = e.nbt.get("block_state") {
            let spec = match b {
                Value::String(s) => s.clone(),
                v => {
                    let name = v["Name"].as_str().unwrap_or("air");
                    let props = v["Properties"].as_object().map(|p| p.iter().map(|(k, v)| format!("{}={}", k, v.as_str().unwrap_or(""))).collect::<Vec<_>>().join(",")).unwrap_or_default();
                    format!("{}[{}]", name, props)
                }
            };
            o.insert("b".into(), Value::from(self.block_id(&spec).unwrap_or(0)));
        }
        Value::Object(o)
    }

    pub fn full_sync(&self, env: &mut Env, to: u64) {
        let blocks: Vec<Value> = self.diff.iter().map(|(k, v)| serde_json::json!([k.0, k.1, k.2, v])).collect();
        let ents: Vec<Value> = self.ents.iter().map(|e| self.ent_json(env, e)).collect();
        let extra = serde_json::json!({ "full": true, "blocks": blocks, "ents": ents, "removed": [] });
        env.events.push(exec::ev("pk_sync", Some(to), extra));
    }

    pub fn delta_sync(&mut self, env: &mut Env) {
        let dirty: Vec<Value> = self.ents.iter().filter(|e| e.dirty).map(|e| self.ent_json(env, e)).collect();
        for e in self.ents.iter_mut() {
            e.dirty = false;
        }
        if self.changes.is_empty() && dirty.is_empty() && self.removed.is_empty() {
            return;
        }
        let blocks: Vec<Value> = self.changes.drain(..).map(|c| serde_json::json!([c.0, c.1, c.2, c.3])).collect();
        let removed: Vec<u64> = self.removed.drain(..).collect();
        env.events.push(exec::ev("pk_sync", None, serde_json::json!({ "blocks": blocks, "ents": dirty, "removed": removed })));
    }

    pub fn click_entity(&mut self, env: &Env, pid: u64, eye: (f64, f64, f64), dir: (f64, f64, f64), key: &str) {
        let tick = self.tick;
        if !env.players.contains_key(&pid) {
            return;
        }
        let stamp = serde_json::json!({ "player": exec::uuid_ints(&format!("{:032x}", pid)), "timestamp": tick });
        for e in self.ents.iter_mut().filter(|e| e.kind == "interaction") {
            let w = e.nbt["width"].as_f64().unwrap_or(1.0) / 2.0;
            let h = e.nbt["height"].as_f64().unwrap_or(1.0);
            let hit = (1..=90).any(|i| {
                let t = i as f64 * 0.05;
                let p = (eye.0 + dir.0 * t, eye.1 + dir.1 * t, eye.2 + dir.2 * t);
                (p.0 - e.pos.0).abs() <= w && (p.2 - e.pos.2).abs() <= w && p.1 >= e.pos.1 && p.1 <= e.pos.1 + h
            });
            if hit {
                if let Some(o) = e.nbt.as_object_mut() {
                    o.insert(key.to_string(), stamp.clone());
                }
            }
        }
    }
}

pub fn tp_event(id: u64, pos: (f64, f64, f64), yaw: f64, pitch: f64) -> GameEvent {
    exec::ev("pk_tp", Some(id), serde_json::json!({ "x": pos.0, "y": pos.1, "z": pos.2, "yaw": yaw, "pitch": pitch }))
}
