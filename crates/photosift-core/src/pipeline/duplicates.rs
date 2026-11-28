//! Step 4: exact copies and near-identical bursts; the best shot of each group is kept.

use std::collections::HashMap;
use std::sync::LazyLock;

use anyhow::Result;
use chrono::NaiveDateTime;
use regex::Regex;
use serde_json::{Value, json};

use crate::db::{Row, RowExt};
use crate::fields;
use crate::heuristics::hamming;

use super::{Ctx, ISO};

static COPY_WORDS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)backup|sauvegarde|copy|copie|kopie|\(\d+\)|export|old|ancien").unwrap());

/// Which member of a duplicate group to keep: sharpest and largest, then the original rather than a copy.
fn quality(m: &Row) -> (i64, i64, i64, i64) {
    let pixels = (m.i("width").max(1) * m.i("height").max(1)) as f64;
    (
        (m.f("sharpness") * (pixels + 2.0).ln()).round() as i64,
        m.i("size"),
        -(COPY_WORDS.find_iter(m.s("rel")).count() as i64),
        -(m.s("rel").len() as i64),
    )
}

fn parse_iso(s: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(s.get(..19).unwrap_or(s), ISO).ok()
}

/// Exact copies (same bytes) anywhere, and near-identical shots taken within a few minutes.
pub fn find_duplicates(ctx: &Ctx) -> Result<Value> {
    ctx.progress("duplicates", 0, 1, ctx.t("Looking for duplicates…", &[]));
    let (max_distance, window_s) = (6, 900i64);
    let rows = ctx.catalog.query(
        "SELECT id, rel, kind, sha1, dhash, taken_at, sharpness, width, height, size, heur_category, heur_conf \
         FROM items WHERE error IS NULL AND sha1 IS NOT NULL AND companion_of IS NULL \
         AND COALESCE(heur_category, '') != 'junk' ORDER BY taken_at",
        &[],
    )?;
    let mut parent: Vec<usize> = (0..rows.len()).collect();
    fn find(p: &mut [usize], mut x: usize) -> usize {
        while p[x] != x {
            p[x] = p[p[x]];
            x = p[x];
        }
        x
    }
    let union = |p: &mut Vec<usize>, a: usize, b: usize| {
        let (ra, rb) = (find(p, a), find(p, b));
        p[ra] = rb;
    };
    let mut exact: HashMap<&str, usize> = HashMap::new();
    for (i, r) in rows.iter().enumerate() {
        match exact.get(r.s("sha1")) {
            Some(&j) => union(&mut parent, i, j),
            None => {
                exact.insert(r.s("sha1"), i);
            }
        }
    }
    let images: Vec<(usize, i64)> = rows
        .iter()
        .enumerate()
        .filter(|(_, r)| r.opt_s("dhash").is_some() && r.s("kind") != "video")
        .filter_map(|(i, r)| Some((i, parse_iso(r.s("taken_at"))?.and_utc().timestamp())))
        .collect();
    for (a, &(i, ti)) in images.iter().enumerate() {
        for &(j, tj) in &images[a + 1..] {
            if tj - ti > window_s {
                break;
            }
            if hamming(rows[i].s("dhash"), rows[j].s("dhash")) <= max_distance {
                union(&mut parent, i, j);
            }
        }
    }
    let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in 0..rows.len() {
        let root = find(&mut parent, i);
        groups.entry(root).or_default().push(i);
    }
    let (mut updates, mut dup_count, mut group_count) = (vec![], 0, 0);
    for members in groups.values().filter(|m| m.len() > 1) {
        group_count += 1;
        let gid = members.iter().map(|&i| rows[i].i("id")).min().unwrap_or(0);
        let best = *members.iter().max_by_key(|&&i| quality(&rows[i])).unwrap();
        for &i in members {
            let m = &rows[i];
            let is_best = i == best;
            let mut f = fields! {"dup_group" => gid, "best_in_group" => is_best as i64};
            let already_bad = matches!(m.s("heur_category"), "blurry" | "accidental" | "screenshot" | "junk")
                && m.f("heur_conf") >= 0.85;
            if !is_best && !already_bad {
                let same = m.s("sha1") == rows[best].s("sha1");
                let best_name = rows[best].s("rel").rsplit('/').next().unwrap_or("").to_string();
                let text = if same { "exact copy of {name}" } else { "near-identical to a sharper shot: {name}" };
                f.extend(fields! {
                    "heur_category" => "duplicate",
                    "heur_conf" => if same { 0.99 } else { 0.8 },
                    "heur_reason" => ctx.t(text, &[("name", &best_name)]),
                });
                dup_count += 1;
            }
            updates.push((m.i("id"), f));
        }
    }
    ctx.catalog.update_many(&updates)?;
    ctx.say(ctx.t("Duplicates: {n} extra copies in {g} groups", &[("n", &dup_count), ("g", &group_count)]));
    Ok(json!({"duplicates": dup_count}))
}
