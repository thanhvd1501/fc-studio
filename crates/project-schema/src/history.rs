use crate::{AppError, Project};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::VecDeque;

/// Serializable view of edit history for the desktop UI. Project snapshots remain
/// local to the Rust process; only labels and availability cross the IPC boundary.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CommandStackState {
    pub can_undo: bool,
    pub can_redo: bool,
    pub undo_label: Option<String>,
    pub redo_label: Option<String>,
    pub undo_count: u32,
    pub redo_count: u32,
}

#[derive(Debug, Clone)]
struct HistoryEntry {
    label: String,
    before: Project,
    after: Project,
}

/// Bounded snapshot-based history for transactional project edits.
///
/// `execute` applies an edit to the live project and records it only when the
/// closure succeeds and changes the project. Failed edits are rolled back.
#[derive(Debug, Clone)]
pub struct CommandStack {
    undo: VecDeque<HistoryEntry>,
    redo: Vec<HistoryEntry>,
    limit: usize,
}

impl Default for CommandStack {
    fn default() -> Self {
        Self::new(100)
    }
}

impl CommandStack {
    pub fn new(limit: usize) -> Self {
        Self {
            undo: VecDeque::new(),
            redo: Vec::new(),
            limit,
        }
    }

    pub fn execute<F>(
        &mut self,
        label: impl Into<String>,
        project: &mut Project,
        edit: F,
    ) -> Result<(), AppError>
    where
        F: FnOnce(&mut Project) -> Result<(), AppError>,
    {
        let before = project.clone();
        if let Err(error) = edit(project) {
            *project = before;
            return Err(error);
        }
        if let Err(error) = project.validate() {
            *project = before;
            return Err(error);
        }
        if *project == before {
            return Ok(());
        }
        if self.limit == 0 {
            self.redo.clear();
            return Ok(());
        }
        let after = project.clone();
        self.undo.push_back(HistoryEntry {
            label: label.into(),
            before,
            after,
        });
        while self.undo.len() > self.limit {
            self.undo.pop_front();
        }
        self.redo.clear();
        Ok(())
    }

    pub fn undo(&mut self, project: &mut Project) -> Result<Option<String>, AppError> {
        let Some(entry) = self.undo.pop_back() else {
            return Ok(None);
        };
        if *project != entry.after {
            self.undo.push_back(entry);
            return Err(AppError::new(
                "history_conflict",
                "project changed outside the CommandStack; undo was not applied",
            ));
        }
        *project = entry.before.clone();
        let label = entry.label.clone();
        self.redo.push(entry);
        Ok(Some(label))
    }

    pub fn redo(&mut self, project: &mut Project) -> Result<Option<String>, AppError> {
        let Some(entry) = self.redo.pop() else {
            return Ok(None);
        };
        if *project != entry.before {
            self.redo.push(entry);
            return Err(AppError::new(
                "history_conflict",
                "project changed outside the CommandStack; redo was not applied",
            ));
        }
        *project = entry.after.clone();
        let label = entry.label.clone();
        self.undo.push_back(entry);
        Ok(Some(label))
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn undo_label(&self) -> Option<&str> {
        self.undo.back().map(|entry| entry.label.as_str())
    }
    pub fn redo_label(&self) -> Option<&str> {
        self.redo.last().map(|entry| entry.label.as_str())
    }

    pub fn state(&self) -> CommandStackState {
        CommandStackState {
            can_undo: self.can_undo(),
            can_redo: self.can_redo(),
            undo_label: self.undo_label().map(str::to_owned),
            redo_label: self.redo_label().map(str::to_owned),
            undo_count: self.undo.len().min(u32::MAX as usize) as u32,
            redo_count: self.redo.len().min(u32::MAX as usize) as u32,
        }
    }
}
