//! Scoring the embeddings: zero-shot against the class texts, the learnt head, its calibration.

use std::collections::BTreeMap;

use ndarray::{Array1, Array2, Axis};
use serde_json::{Value, json};

use super::*;

pub(super) fn softmax_rows(z: &mut Array2<f32>) {
    for mut row in z.rows_mut() {
        let max = row.fold(f32::MIN, |a, &b| a.max(b));
        row.mapv_inplace(|v| (v - max).exp());
        let sum = row.sum();
        row.mapv_inplace(|v| v / sum);
    }
}

pub fn to_matrix(rows: &[Vec<f32>]) -> Array2<f32> {
    let d = rows.first().map(Vec::len).unwrap_or(0);
    Array2::from_shape_vec((rows.len(), d), rows.concat()).expect("same dimension")
}

/// Zero-shot probabilities over HEAD_CLASSES ("other" is always 0: zero-shot has no such class).
pub fn zero_shot(emb: &Array2<f32>) -> Array2<f32> {
    let classes = to_matrix(&BANK.embeddings);
    let mut z = emb.dot(&classes.t()) * BANK.logit_scale;
    softmax_rows(&mut z);
    let mut out = Array2::zeros((emb.nrows(), HEAD_CLASSES.len()));
    out.slice_mut(ndarray::s![.., ..CLASSES.len()]).assign(&z);
    out
}

pub fn label_of(category: &str) -> usize {
    HEAD_CLASSES.iter().position(|c| *c == category && *c != "other").unwrap_or(HEAD_CLASSES.len() - 1)
}

#[derive(Clone, Debug)]
pub struct Head {
    pub w: Array2<f32>, // (dim, k)
    pub b: Array1<f32>, // (k,)
}

impl Head {
    pub fn proba(&self, emb: &Array2<f32>) -> Array2<f32> {
        let mut z = emb.dot(&self.w) + &self.b;
        softmax_rows(&mut z);
        z
    }

    pub fn to_json(&self) -> Value {
        json!({"w": self.w.outer_iter().map(|r| r.to_vec()).collect::<Vec<_>>(), "b": self.b.to_vec()})
    }

    pub fn from_json(v: &Value) -> Option<Self> {
        let rows: Vec<Vec<f32>> = serde_json::from_value(v["w"].clone()).ok()?;
        let b: Vec<f32> = serde_json::from_value(v["b"].clone()).ok()?;
        Some(Self { w: to_matrix(&rows), b: Array1::from(b) })
    }
}

/// Multinomial logistic regression, full-batch gradient descent, class-balanced.
pub fn train_head(emb: &Array2<f32>, labels: &[usize], epochs: usize) -> Head {
    let (n, d) = emb.dim();
    let k = HEAD_CLASSES.len();
    let mut y = Array2::<f32>::zeros((n, k));
    let mut counts = vec![0f32; k];
    for (i, &l) in labels.iter().enumerate() {
        y[[i, l]] = 1.0;
        counts[l] += 1.0;
    }
    let weights = Array1::from_iter(labels.iter().map(|&l| n as f32 / (k as f32 * counts[l].max(1.0))));
    let (lr, l2) = (0.5f32, 1e-3f32);
    let mut w = Array2::<f32>::zeros((d, k));
    let mut b = Array1::<f32>::zeros(k);
    let wcol = weights.insert_axis(Axis(1));
    for _ in 0..epochs {
        let mut p = emb.dot(&w) + &b;
        softmax_rows(&mut p);
        let g = (p - &y) * &wcol / n as f32;
        w = &w - &((emb.t().dot(&g) + &w * l2) * lr);
        b = &b - &(g.sum_axis(Axis(0)) * lr);
    }
    Head { w, b }
}

/// Out-of-fold probabilities, to measure and calibrate the head on verdicts it was not trained on.
pub fn cross_validate(emb: &Array2<f32>, labels: &[usize], folds: usize, epochs: usize) -> Array2<f32> {
    let n = labels.len();
    let mut order: Vec<usize> = (0..n).collect();
    fastrand::Rng::with_seed(0).shuffle(&mut order);
    let mut proba = Array2::<f32>::zeros((n, HEAD_CLASSES.len()));
    for f in 0..folds {
        let test: Vec<usize> = order.iter().copied().skip(f).step_by(folds).collect();
        let mut in_test = vec![false; n];
        test.iter().for_each(|&i| in_test[i] = true);
        let train: Vec<usize> = (0..n).filter(|&i| !in_test[i]).collect();
        let head =
            train_head(&emb.select(Axis(0), &train), &train.iter().map(|&i| labels[i]).collect::<Vec<_>>(), epochs);
        let p = head.proba(&emb.select(Axis(0), &test));
        for (row, &i) in test.iter().enumerate() {
            proba.row_mut(i).assign(&p.row(row));
        }
    }
    proba
}

pub(super) fn argmax(row: ndarray::ArrayView1<f32>) -> usize {
    row.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map(|(i, _)| i).unwrap_or(0)
}

/// Lowest threshold per decide-alone class at which level 1 agrees with Claude at least `target` of the time.
pub fn calibrate_thresholds(proba: &Array2<f32>, labels: &[usize], target: f64) -> BTreeMap<String, f64> {
    let top: Vec<usize> = proba.rows().into_iter().map(argmax).collect();
    let mut out = BTreeMap::new();
    for c in DECIDE_ALONE {
        let i = label_of(c);
        let mut best = None;
        for step in 0..100 {
            let t = 0.5 + step as f64 * (0.495 / 99.0);
            let chosen: Vec<usize> = (0..labels.len()).filter(|&r| top[r] == i && proba[[r, i]] as f64 >= t).collect();
            if chosen.len() < 20 {
                break;
            }
            let agree = chosen.iter().filter(|&&r| labels[r] == i).count() as f64 / chosen.len() as f64;
            if agree >= target {
                best = Some(t);
                break;
            }
        }
        out.insert(c.to_string(), best.unwrap_or(1.01)); // never decide alone if the target is not reachable
    }
    out
}

/// How often level 1 would decide alone, and how often it would then agree with Claude.
pub fn head_metrics(proba: &Array2<f32>, labels: &[usize], thresholds: &BTreeMap<String, f64>, mode: &str) -> Value {
    let top: Vec<usize> = proba.rows().into_iter().map(argmax).collect();
    let decided: Vec<bool> = (0..labels.len())
        .map(|r| thresholds.iter().any(|(c, t)| top[r] == label_of(c) && proba[[r, label_of(c)]] as f64 >= *t))
        .collect();
    let n = labels.len().max(1) as f64;
    let accuracy = (0..labels.len()).filter(|&r| top[r] == labels[r]).count() as f64 / n;
    let nd = decided.iter().filter(|d| **d).count();
    let agree = (0..labels.len()).filter(|&r| decided[r] && top[r] == labels[r]).count();
    let round4 = |x: f64| (x * 1e4).round() / 1e4;
    json!({
        "mode": mode,
        "verdicts": labels.len(),
        "accuracy": round4(accuracy),
        "decided_share": round4(nd as f64 / n),
        "decided_agreement": if nd > 0 { json!(round4(agree as f64 / nd as f64)) } else { Value::Null },
        "thresholds": thresholds,
    })
}

pub fn top_class(row: ndarray::ArrayView1<f32>) -> (&'static str, f64) {
    let i = argmax(row);
    (HEAD_CLASSES[i], row[i] as f64)
}
