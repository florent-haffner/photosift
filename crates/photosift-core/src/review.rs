//! What the review screens read and change in a job's catalog: items page by page, counts per period, decisions.

use std::collections::{HashMap, HashSet};

use anyhow::Result;
use serde_json::{Value, json};

use crate::catalog::{Catalog, DECISION_SQL};
use crate::db::{Row, RowExt, marks};

/// One photo or video as the review shows it.
#[derive(Clone, Debug, Default)]
pub struct Item {
    pub id: i64,
    pub rel: String,
    pub kind: String,
    pub size: i64,
    pub width: i64,
    pub height: i64,
    pub duration: f64,
    pub taken_at: Option<String>,
    pub date_source: String,
    pub period: String,
    pub camera: String,
    pub sharpness: Option<f64>,
    pub category: String,
    /// Effective decision: the user's, else the suggestion.
    pub decision: String,
    pub auto_decision: String,
    pub user_decision: Option<String>,
    pub heur_reason: String,
    pub ai_category: Option<String>,
    pub ai_reason: String,
    pub ai_caption: String,
    pub verdict_source: Option<String>,
    pub has_thumb: bool,
    pub error: Option<String>,
    /// The copy kept in this item's duplicate group, when it is not this one.
    pub dup_best_id: Option<i64>,
    pub has_raw: bool,
    pub has_live: bool,
    /// From the photo's XMP: star rating (−1 = rejected), colour label, edited, and by which editor.
    pub xmp_rating: Option<i64>,
    pub xmp_label: Option<String>,
    pub xmp_edited: bool,
    pub xmp_tool: Option<String>,
}

impl Item {
    fn from_row(r: &Row) -> Self {
        let s = |k: &str| r.s(k).to_string();
        let opt = |k: &str| r.opt_s(k).map(str::to_string);
        Self {
            id: r.i("id"),
            rel: s("rel"),
            kind: s("kind"),
            size: r.i("size"),
            width: r.i("width"),
            height: r.i("height"),
            duration: r.f("duration"),
            taken_at: opt("taken_at"),
            date_source: s("date_source"),
            period: r.opt_s("period").unwrap_or("unknown").to_string(),
            camera: s("camera"),
            sharpness: r.opt_f("sharpness"),
            category: r.opt_s("category").unwrap_or("pending").to_string(),
            decision: s("decision"),
            auto_decision: s("auto_decision"),
            user_decision: opt("user_decision"),
            heur_reason: s("heur_reason"),
            ai_category: opt("ai_category"),
            ai_reason: s("ai_reason"),
            ai_caption: s("ai_caption"),
            verdict_source: opt("verdict_source"),
            has_thumb: r.opt_s("thumb").is_some(),
            error: opt("error"),
            xmp_rating: r.opt_i("xmp_rating"),
            xmp_label: opt("xmp_label"),
            xmp_edited: r.opt_i("xmp_edited") == Some(1),
            xmp_tool: opt("xmp_tool"),
            ..Default::default()
        }
    }

    pub fn name(&self) -> &str {
        self.rel.rsplit('/').next().unwrap_or(&self.rel)
    }
}

/// Which items a review tab shows. `None` = no constraint.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filter {
    pub period: Option<String>,
    pub decision: Option<String>,
}

impl Filter {
    fn sql(&self) -> (String, Vec<Value>) {
        let (mut q, mut params) = (vec!["1=1".to_string()], vec![]);
        if let Some(p) = &self.period {
            q.push("COALESCE(period,'unknown')=?".into());
            params.push(json!(p));
        }
        if let Some(d) = &self.decision {
            q.push(format!("{DECISION_SQL}=?"));
            params.push(json!(d));
        }
        (q.join(" AND "), params)
    }
}

pub fn count(catalog: &Catalog, filter: &Filter) -> Result<usize> {
    let (q, params) = filter.sql();
    Ok(catalog.count(&format!("SELECT COUNT(*) FROM items WHERE {q}"), &params)? as usize)
}

/// A page of items, in date order, with what the review needs about their duplicates and companions.
pub fn items(catalog: &Catalog, filter: &Filter, limit: usize, offset: usize) -> Result<Vec<Item>> {
    let (q, params) = filter.sql();
    let rows = catalog.items(&q, &params, Some(limit.max(1)), offset)?;
    let mut out: Vec<Item> = rows.iter().map(Item::from_row).collect();
    let groups: Vec<Value> = {
        let mut g: Vec<i64> = rows.iter().filter_map(|r| r.opt_i("dup_group")).collect();
        g.sort();
        g.dedup();
        g.into_iter().map(|x| json!(x)).collect()
    };
    let mut best: HashMap<i64, i64> = HashMap::new();
    for chunk in groups.chunks(900) {
        let sql =
            format!("SELECT dup_group, id FROM items WHERE best_in_group=1 AND dup_group IN ({})", marks(chunk.len()));
        best.extend(catalog.query(&sql, chunk)?.iter().map(|r| (r.i("dup_group"), r.i("id"))));
    }
    let ids: Vec<Value> = out.iter().map(|i| json!(i.id)).collect();
    let (mut with_raw, mut with_live) = (HashSet::new(), HashSet::new());
    for chunk in ids.chunks(900) {
        let sql = format!("SELECT companion_of, kind FROM items WHERE companion_of IN ({})", marks(chunk.len()));
        for r in catalog.query(&sql, chunk)? {
            if r.s("kind") == "raw" {
                with_raw.insert(r.i("companion_of"))
            } else {
                with_live.insert(r.i("companion_of"))
            };
        }
    }
    for (item, row) in out.iter_mut().zip(&rows) {
        item.dup_best_id = row.opt_i("dup_group").and_then(|g| best.get(&g).copied()).filter(|b| *b != item.id);
        item.has_raw = with_raw.contains(&item.id);
        item.has_live = with_live.contains(&item.id);
    }
    Ok(out)
}

#[derive(Clone, Debug, Default)]
pub struct Period {
    pub period: String,
    pub total: i64,
    pub keep: i64,
    pub delete: i64,
    pub review: i64,
    pub delete_bytes: i64,
}

/// Counts per period, newest first.
pub fn periods(catalog: &Catalog) -> Result<Vec<Period>> {
    Ok(catalog
        .periods()?
        .iter()
        .map(|r| Period {
            period: r.s("period").to_string(),
            total: r.i("total"),
            keep: r.i("keep"),
            delete: r.i("del"),
            review: r.i("review"),
            delete_bytes: r.i("delete_bytes"),
        })
        .collect())
}

#[derive(Clone, Debug, Default)]
pub struct Totals {
    pub total: i64,
    pub bytes: i64,
    pub keep: i64,
    pub delete: i64,
    pub review: i64,
    pub delete_bytes: i64,
    pub errors: i64,
}

pub fn totals(catalog: &Catalog) -> Result<Totals> {
    let r = catalog.totals()?;
    Ok(Totals {
        total: r.i("total"),
        bytes: r.i("bytes"),
        keep: r.i("keep"),
        delete: r.i("del"),
        review: r.i("review"),
        delete_bytes: r.i("delete_bytes"),
        errors: r.i("errors"),
    })
}

/// Keep, delete or check items; `None` goes back to the suggestion. RAW pairs and Live Photos follow.
pub fn decide(catalog: &Catalog, ids: &[i64], decision: Option<&str>) -> Result<usize> {
    catalog.set_user_decision(ids, decision)
}

/// The same for every item of `filter` (a whole period, a whole tab).
pub fn decide_all(catalog: &Catalog, filter: &Filter, decision: Option<&str>) -> Result<usize> {
    let (q, params) = filter.sql();
    let ids: Vec<i64> =
        catalog.query(&format!("SELECT id FROM items WHERE {q}"), &params)?.iter().map(|r| r.i("id")).collect();
    catalog.set_user_decision(&ids, decision)
}
