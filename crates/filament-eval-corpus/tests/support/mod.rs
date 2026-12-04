// SPDX-License-Identifier: AGPL-3.0-or-later
//! Shared builders for the corpus tests.
#![allow(dead_code, missing_docs)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use filament_eval_corpus::{CaseMembers, CaseRecord, PackageId, Source, SourceLabels, SourceRef};

/// A case record with fixed members and the given `case_id`.
pub fn case(case_id: &str) -> CaseRecord {
    CaseRecord::new(CaseMembers {
        case_id: case_id.to_owned(),
        source: Source {
            identity: SourceLabels {
                authority: "fsl".to_owned(),
                identity: "u".to_owned(),
                revision_namespace: "none".to_owned(),
                revision: "0".to_owned(),
            },
            path: "u.fsl".to_owned(),
            text: "t".to_owned(),
        },
        dependencies: Vec::new(),
        package_id: PackageId {
            identity: "p".to_owned(),
            version: "1".to_owned(),
            sources: vec![SourceRef {
                authority: "fsl".to_owned(),
                identity: "u".to_owned(),
            }],
        },
        function: "count".to_owned(),
        arguments: vec![serde_json::json!({"integer": "3"})],
        object_environment: None,
        limits: BTreeMap::new(),
        generated_bodies: Vec::new(),
        expected: None,
    })
}

/// A scratch bundle directory holding one `cases.jsonl`, removed on drop.
pub struct Bundle {
    dir: PathBuf,
}

impl Bundle {
    pub fn with_bytes(name: &str, bytes: &[u8]) -> Self {
        let dir = std::env::temp_dir().join(format!("corpus-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create scratch dir");
        std::fs::write(dir.join("cases.jsonl"), bytes).expect("write cases.jsonl");
        Self { dir }
    }

    pub fn empty_dir(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("corpus-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create scratch dir");
        Self { dir }
    }

    pub fn path(&self) -> &Path {
        &self.dir
    }
}

impl Drop for Bundle {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
