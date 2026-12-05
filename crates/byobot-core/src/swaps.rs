//! Swaps ranked by the muscles they share and the equipment you have, as the app ranks them.

use std::collections::BTreeSet;

use serde_json::Value;

const KINDS: [&str; 5] = ["strength", "cardio", "conditioning", "mobility", "core"];

#[derive(Debug, Clone, PartialEq)]
pub struct Swap<'a> {
    pub id: &'a str,
    pub activity: &'a Value,
    pub score: f64,
    pub missing_equipment: Vec<String>,
}

fn names<'a>(v: &'a Value, key: &str) -> BTreeSet<&'a str> {
    v[key].as_array().into_iter().flatten().filter_map(Value::as_str).collect()
}

/// Its load type and the kit it needs; your own body you always have.
pub fn needs(activity: &Value) -> Vec<String> {
    let load = activity["load_type"].as_str().filter(|l| *l != "bodyweight");
    let kit = activity["equipment"].as_array().into_iter().flatten().filter_map(Value::as_str);
    load.into_iter().chain(kit).map(String::from).collect()
}

/// Activities that work the same muscles as `original`, the ones you have the equipment for first. `equipment` None
/// means you have everything.
pub fn alternatives<'a>(
    original: &str,
    library: &'a [(String, Value)],
    equipment: Option<&BTreeSet<String>>,
    limit: usize,
) -> Vec<Swap<'a>> {
    let Some((_, o)) = library.iter().find(|(id, _)| id == original) else { return vec![] };
    let (p, s) = (names(&o["targets"], "main"), names(&o["targets"], "synergists"));
    let kinds: BTreeSet<&str> = names(o, "tags").into_iter().filter(|t| KINDS.contains(t)).collect();
    let mut out = vec![];
    for (id, c) in library {
        let (cp, cs) = (names(&c["targets"], "main"), names(&c["targets"], "synergists"));
        if id == original || p.is_disjoint(&cp) || !kinds.is_empty() && kinds.is_disjoint(&names(c, "tags")) {
            continue;
        }
        let shared = 3 * p.intersection(&cp).count();
        let support = p.intersection(&cs).count() + s.intersection(&cp).count();
        let penalty = 1.5 * cp.difference(&p).count() as f64 + p.difference(&cp).count() as f64;
        let score = (shared + support) as f64 + 0.5 * s.intersection(&cs).count() as f64 - penalty;
        if score <= 0.0 {
            continue;
        }
        let missing =
            equipment.map_or_else(Vec::new, |have| needs(c).into_iter().filter(|n| !have.contains(n)).collect());
        out.push(Swap { id, activity: c, score, missing_equipment: missing });
    }
    let name = |a: &Swap| a.activity["name"].as_str().unwrap_or_default().to_string();
    out.sort_by(|a, b| {
        (!a.missing_equipment.is_empty())
            .cmp(&!b.missing_equipment.is_empty())
            .then(b.score.total_cmp(&a.score))
            .then_with(|| name(a).cmp(&name(b)))
    });
    out.truncate(limit);
    out
}
