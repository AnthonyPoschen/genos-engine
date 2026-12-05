//! The mesh documents `genos-editor` and `genos-mesh` hand the scene program:
//! mesh-workbench workspaces opened by name. This is the one place that links
//! mesh-workbench for them (ADR 0042), so the editor's viewer can read a
//! workspace as well as a native mesh or an asset.

use std::path::Path;

use genos_json::Value;
use genos_scene_program::{JournalEntry, MeshDocuments};

pub struct Documents(genos_meshbench::Documents);

impl MeshDocuments for Documents {
    fn open(&mut self, name: &str, dir: &Path) -> Result<u64, String> {
        self.0.open(name, dir)
    }
    fn close(&mut self, name: &str) -> Result<(), String> {
        self.0.close(name)
    }
    fn names(&self) -> Vec<String> {
        self.0.names().into_iter().map(str::to_owned).collect()
    }
    fn revision(&self, name: &str) -> Result<u64, String> {
        self.0.revision(name)
    }
    fn journal(&self, name: &str) -> Result<Vec<JournalEntry>, String> {
        Ok(self
            .0
            .journal(name)?
            .iter()
            .map(|e| JournalEntry { author: e.author.clone(), commands: e.commands.clone(), before: e.before, after: e.after, requests: Vec::new(), replies: Vec::new() })
            .collect())
    }
    fn execute(&mut self, name: &str, author: &str, request: &Value, expect_revision: Option<u64>) -> Result<Value, String> {
        self.0.execute(name, author, request, expect_revision)
    }
    fn undo(&mut self, name: &str, author: &str) -> Result<Value, String> {
        self.0.undo(name, author)
    }
    fn directory(&self, name: &str) -> Option<std::path::PathBuf> {
        self.0.directory(name)
    }
}

pub fn open_documents() -> Box<dyn MeshDocuments> {
    Box::new(Documents(genos_meshbench::Documents::new()))
}
