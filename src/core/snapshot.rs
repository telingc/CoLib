//! One immutable projection per service. Private focus, receipts and live
//! membership are applied after reading and never cached here.
use super::{
    db::Db,
    vault::{load_or_build_dashboard, DashboardData, DashboardGraphNode},
};
use anyhow::Result;
use std::{
    collections::HashMap,
    fs,
    path::Path,
    sync::{Arc, Mutex, OnceLock},
    time::SystemTime,
};

#[derive(Default)]
pub(super) struct Cache(Mutex<Option<Arc<Snapshot>>>);

pub(super) struct Snapshot {
    stamp: (SystemTime, u64),
    pub data: DashboardData,
    adjacent: OnceLock<HashMap<String, Vec<usize>>>,
}

fn stamp(path: &Path) -> Option<(SystemTime, u64)> {
    let m = fs::metadata(path).ok()?;
    Some((m.modified().ok()?, m.len()))
}

impl Cache {
    pub fn read(&self, vault: &Path, db: &Db) -> Result<Arc<Snapshot>> {
        let path = vault.join("dashboard-data.json");
        let mut slot = self.0.lock().unwrap();
        let version = stamp(&path);
        if let Some(cached) = slot.as_ref().filter(|s| Some(s.stamp) == version) {
            return Ok(cached.clone());
        }
        let data = load_or_build_dashboard(vault, db)?;
        let after = stamp(&path);
        let snapshot = Arc::new(Snapshot {
            stamp: after.unwrap_or((SystemTime::UNIX_EPOCH, 0)),
            data,
            adjacent: OnceLock::new(),
        });
        // Do not attach old content to a newer timestamp if an external
        // refresh replaced the snapshot between stat and read.
        if version.is_some() && after == version {
            *slot = Some(snapshot.clone());
        } else {
            *slot = None;
        }
        Ok(snapshot)
    }

    pub fn clear(&self) {
        self.0.lock().unwrap().take();
    }
}

impl Snapshot {
    pub fn related(&self, id: &str) -> Vec<DashboardGraphNode> {
        let graph = &self.data.graph;
        let lookup = self.adjacent.get_or_init(|| {
            let indices: HashMap<&str, usize> = graph
                .nodes
                .iter()
                .enumerate()
                .map(|(idx, node)| (node.id.as_str(), idx))
                .collect();
            let mut result: HashMap<String, Vec<usize>> = HashMap::new();
            for e in &graph.edges {
                if let (Some(&a), Some(&b)) = (
                    indices.get(e.source.as_str()),
                    indices.get(e.target.as_str()),
                ) {
                    result.entry(e.source.clone()).or_default().push(b);
                    result.entry(e.target.clone()).or_default().push(a);
                }
            }
            for adjacent in result.values_mut() {
                adjacent.sort_unstable();
                adjacent.dedup();
            }
            result
        });
        lookup
            .get(id)
            .into_iter()
            .flatten()
            .map(|&i| graph.nodes[i].clone())
            .collect()
    }
}
