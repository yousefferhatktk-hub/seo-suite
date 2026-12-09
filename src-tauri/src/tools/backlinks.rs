//! Backlink analysis through the DataForSEO Backlinks API.

use serde::Deserialize;
use serde_json::{json, Value};

use super::dfs;
use crate::domain::normalize_domain;
use crate::settings::Settings;

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct BacklinkRequest {
    /// summary | backlinks | referring_domains | anchors | gap
    pub kind: String,
    pub target: String,
    /// For "backlinks": live | new | lost.
    #[serde(default)]
    pub status: String,
    /// For "backlinks": one per domain instead of every link.
    #[serde(default)]
    pub one_per_domain: bool,
    /// For "gap": competitor domains.
    #[serde(default)]
    pub competitors: Vec<String>,
    #[serde(default)]
    pub limit: Option<u32>,
}

/// Returns `tasks[0].result[0]` of the matching endpoint (an object with
/// `items` for list endpoints, or the summary object).
pub async fn run(s: &Settings, req: BacklinkRequest) -> Result<Value, String> {
    let target = normalize_domain(&req.target);
    if target.is_empty() {
        return Err("Site adresi boş".into());
    }
    let limit = req.limit.unwrap_or(200).min(1000);
    let (path, task) = match req.kind.as_str() {
        "summary" => ("/v3/backlinks/summary/live", json!({ "target": target, "include_subdomains": true, "rank_scale": "one_hundred" })),
        "backlinks" => {
            let mut t = json!({
                "target": target,
                "limit": limit,
                "mode": if req.one_per_domain { "one_per_domain" } else { "as_is" },
                "order_by": ["rank,desc"],
                "rank_scale": "one_hundred",
                "backlinks_status_type": if req.status == "lost" { "lost" } else { "live" },
            });
            if req.status == "new" {
                t["filters"] = json!(["is_new", "=", true]);
            }
            ("/v3/backlinks/backlinks/live", t)
        }
        "referring_domains" => (
            "/v3/backlinks/referring_domains/live",
            json!({ "target": target, "limit": limit, "order_by": ["rank,desc"], "rank_scale": "one_hundred" }),
        ),
        "anchors" => (
            "/v3/backlinks/anchors/live",
            json!({ "target": target, "limit": limit, "order_by": ["backlinks,desc"], "rank_scale": "one_hundred" }),
        ),
        "gap" => {
            let comps: Vec<String> = req.competitors.iter().map(|c| normalize_domain(c)).filter(|c| !c.is_empty()).take(20).collect();
            if comps.is_empty() {
                return Err("Link fırsatı için projeye en az bir rakip ekle".into());
            }
            let targets: serde_json::Map<String, Value> =
                comps.iter().enumerate().map(|(i, c)| ((i + 1).to_string(), json!(c))).collect();
            (
                "/v3/backlinks/domain_intersection/live",
                json!({
                    "targets": targets,
                    "exclude_targets": [target],
                    "limit": limit,
                    "intersection_mode": "partial",
                    "order_by": ["1.rank,desc"],
                    "rank_scale": "one_hundred"
                }),
            )
        }
        other => return Err(format!("Bilinmeyen işlem: {other}")),
    };
    let result = dfs::post(s, path, task).await?;
    Ok(result.get(0).cloned().unwrap_or(Value::Null))
}

/// Flattens a domain_intersection result into rows the UI can show:
/// { domain, competitors_linked, rank, backlinks }.
pub fn flatten_gap(result: &Value) -> Vec<Value> {
    let mut rows = vec![];
    for it in result["items"].as_array().into_iter().flatten() {
        let Some(map) = it["domain_intersection"].as_object() else { continue };
        let mut domain = String::new();
        let (mut rank, mut backlinks, mut linked) = (0i64, 0i64, vec![]);
        for (k, d) in map {
            if d.is_null() {
                continue;
            }
            if domain.is_empty() {
                domain = d["target"].as_str().unwrap_or_default().to_string();
            }
            rank = rank.max(d["rank"].as_i64().unwrap_or(0));
            backlinks += d["backlinks"].as_i64().unwrap_or(0);
            linked.push(k.clone());
        }
        rows.push(json!({
            "domain": domain,
            "rank": rank,
            "backlinks": backlinks,
            "linked": linked,
            "intersections": it["summary"]["intersections_count"].as_i64().unwrap_or(linked.len() as i64),
        }));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gap_rows() {
        let r = json!({"items":[{"domain_intersection":{
            "1":{"target":"blog.com","rank":40,"backlinks":3},
            "2":null},"summary":{"intersections_count":1}}]});
        let rows = flatten_gap(&r);
        assert_eq!(rows[0]["domain"], "blog.com");
        assert_eq!(rows[0]["linked"], json!(["1"]));
    }
}
