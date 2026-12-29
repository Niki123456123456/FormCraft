//! Searchable BrickLib catalogue. Keep the display order separate from the ID map.
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Deserialize)]
pub struct Brick {
    pub id: String,
    pub name: String,
    pub code: String,
    pub status: String,
    #[serde(default)]
    pub connectors: Vec<crate::snapping::Connector>,
    #[serde(default)]
    pub price: Option<f64>,
    #[serde(default)]
    pub currency: String,
    #[serde(skip)]
    search: String,
}

#[derive(Default)]
pub struct Catalog {
    pub bricks: HashMap<String, Brick>,
    order: Vec<String>,
    pub results: Vec<String>,
    pub inline_connectors: bool,
}

impl Catalog {
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let items: Vec<Brick> = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
        let mut catalog = Self::default();
        catalog.inline_connectors = items.iter().any(|b| !b.connectors.is_empty());
        // Older revisions of BrickLib have no connector data yet.
        let mut fallback: HashMap<String, Vec<crate::snapping::Connector>> =
            if catalog.inline_connectors {
                HashMap::new()
            } else {
                serde_json::from_slice(include_bytes!("../assets/bricklib/connectors.json"))
                    .map_err(|e| e.to_string())?
            };
        for mut brick in items {
            if let Some(points) = fallback.remove(&brick.id) {
                brick.connectors = points;
            }
            let id = brick.id.clone();
            if id.is_empty()
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            {
                return Err("Invalid brick ID".into());
            }
            brick.search = format!("{} {} {}", brick.name, brick.code, id).to_lowercase();
            if catalog.bricks.insert(id.clone(), brick).is_some() {
                return Err(format!("Duplicate brick ID: {id}"));
            }
            catalog.order.push(id);
        }
        if catalog.order.is_empty() {
            return Err("Empty catalogue".into());
        }
        catalog.filter("");
        Ok(catalog)
    }

    pub fn filter(&mut self, query: &str) {
        let query = query.trim().to_lowercase();
        self.results = self
            .order
            .iter()
            .filter(|id| {
                let brick = &self.bricks[*id];
                query
                    .split_whitespace()
                    .all(|word| brick.search.contains(word))
            })
            .cloned()
            .collect();
        if !query.is_empty() {
            self.results.sort_by_key(|id| {
                let b = &self.bricks[id];
                !(id.eq_ignore_ascii_case(&query)
                    || b.code.eq_ignore_ascii_case(&query)
                    || b.name.eq_ignore_ascii_case(&query))
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_all_three_fields_and_reset() {
        let mut c = Catalog::parse(
            br#"[
          {"name":"Pin","code":"GDS-892","id":"3673","status":"saved"},
          {"name":"Pin","code":"GDS-2","id":"367","status":"failed"}
        ]"#,
        )
        .unwrap();
        for query in ["pIN 892", "gds-89", "3673"] {
            c.filter(query);
            assert_eq!(c.results, ["3673"]);
        }
        c.filter("367");
        assert_eq!(c.results, ["367", "3673"]);
        c.filter("   ");
        assert_eq!(c.results, ["3673", "367"]);
    }
}
