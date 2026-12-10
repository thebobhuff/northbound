//! Folder management on the local store: create / rename / delete / move,
//! nested paths ("Projects/2026"), and message moves. These are the local
//! half of folder sync — the provider layer (northbound-providers) exposes
//! the same operations against IMAP (CREATE/RENAME/DELETE) and Microsoft
//! Graph mailFolders, and a sync pass reconciles the two. Folder paths use
//! "/" as the hierarchy separator locally regardless of provider delimiter.

use anyhow::{bail, Result};
use rusqlite::params;

use crate::model::Folder;
use crate::store::Store;

/// Folders that must never be renamed or deleted.
pub const SYSTEM_FOLDERS: [&str; 6] = ["Inbox", "Drafts", "Sent", "Archive", "Spam", "Trash"];

pub fn is_system_folder(name: &str) -> bool {
    SYSTEM_FOLDERS.contains(&name)
}

/// One node of the folder tree built from flat "/" paths.
#[derive(Debug, Clone)]
pub struct FolderNode {
    pub name: String,       // leaf name
    pub path: String,       // full path
    pub total: u32,
    pub unread: u32,
    pub children: Vec<FolderNode>,
}

/// Build a tree from a flat folder list. Intermediate parents that have no
/// folder row of their own are synthesized with zero counts.
pub fn folder_tree(folders: &[Folder]) -> Vec<FolderNode> {
    fn insert(nodes: &mut Vec<FolderNode>, parts: &[&str], full: &str, total: u32, unread: u32) {
        let leaf = parts[0].to_string();
        let pos = nodes.iter().position(|n| n.name == leaf);
        let idx = match pos {
            Some(i) => i,
            None => {
                nodes.push(FolderNode {
                    name: leaf,
                    path: parts[..1].join("/"),
                    total: 0,
                    unread: 0,
                    children: Vec::new(),
                });
                nodes.len() - 1
            }
        };
        if parts.len() == 1 {
            nodes[idx].path = full.to_string();
            nodes[idx].total = total;
            nodes[idx].unread = unread;
        } else {
            let child_path = parts[..parts.len()].join("/");
            let _ = child_path;
            insert(&mut nodes[idx].children, &parts[1..], full, total, unread);
            // fix synthesized parent paths progressively
            let prefix: Vec<&str> = full.split('/').collect();
            nodes[idx].path = prefix[..prefix.len() - parts.len() + 1].join("/");
        }
    }
    let mut roots = Vec::new();
    let mut sorted: Vec<&Folder> = folders.iter().collect();
    sorted.sort_by(|a, b| a.name.cmp(&b.name));
    for f in sorted {
        let parts: Vec<&str> = f.name.split('/').collect();
        insert(&mut roots, &parts, &f.name, f.total, f.unread);
    }
    roots
}

impl Store {
    /// Create a folder (and count it as existing locally). `name` may be a
    /// nested path "Projects/2026".
    pub fn create_folder(&self, account_id: &str, name: &str) -> Result<Folder> {
        let name = name.trim().trim_matches('/');
        if name.is_empty() {
            bail!("folder name is empty");
        }
        let f = Folder {
            account_id: account_id.to_string(),
            name: name.to_string(),
            total: 0,
            unread: 0,
        };
        self.upsert_folder(&f)?;
        Ok(f)
    }

    /// Rename a folder, moving every message in it (and in nested
    /// subfolders) to the new path prefix.
    pub fn rename_folder(&self, account_id: &str, old: &str, new: &str) -> Result<()> {
        if is_system_folder(old) {
            bail!("system folder {old} cannot be renamed");
        }
        let new = new.trim().trim_matches('/');
        if new.is_empty() {
            bail!("folder name is empty");
        }
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE folders SET name=?3 WHERE account_id=?1 AND name=?2",
            params![account_id, old, new],
        )?;
        conn.execute(
            "UPDATE folders SET name = ?3 || substr(name, length(?2)+1)
             WHERE account_id=?1 AND substr(name, 1, length(?2)+1) = ?2 || '/'",
            params![account_id, old, new],
        )?;
        conn.execute(
            "UPDATE messages SET folder=?3 WHERE account_id=?1 AND folder=?2",
            params![account_id, old, new],
        )?;
        conn.execute(
            "UPDATE messages SET folder = ?3 || substr(folder, length(?2)+1)
             WHERE account_id=?1 AND substr(folder, 1, length(?2)+1) = ?2 || '/'",
            params![account_id, old, new],
        )?;
        Ok(())
    }

    /// Delete a folder. Messages in it (and subfolders) are moved to Trash —
    /// deleting a folder never deletes mail.
    pub fn delete_folder(&self, account_id: &str, name: &str) -> Result<()> {
        if is_system_folder(name) {
            bail!("system folder {name} cannot be deleted");
        }
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE messages SET folder='Trash'
             WHERE account_id=?1 AND (folder=?2 OR substr(folder, 1, length(?2)+1) = ?2 || '/')",
            params![account_id, name],
        )?;
        conn.execute(
            "DELETE FROM folders WHERE account_id=?1 AND (name=?2 OR substr(name, 1, length(?2)+1) = ?2 || '/')",
            params![account_id, name],
        )?;
        Ok(())
    }

    /// Move one message to another folder (drag-and-drop in the UI, and the
    /// MCP `move_message` tool, land here).
    pub fn move_message(&self, message_id: &str, dest_folder: &str) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let n = conn.execute(
            "UPDATE messages SET folder=?2 WHERE id=?1",
            params![message_id, dest_folder],
        )?;
        Ok(n > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Folder;

    #[test]
    fn tree_nests_paths() {
        let fs = vec![
            Folder { account_id: "a".into(), name: "Inbox".into(), total: 3, unread: 1 },
            Folder { account_id: "a".into(), name: "Projects".into(), total: 1, unread: 0 },
            Folder { account_id: "a".into(), name: "Projects/2026".into(), total: 2, unread: 2 },
        ];
        let t = folder_tree(&fs);
        let proj = t.iter().find(|n| n.name == "Projects").unwrap();
        assert_eq!(proj.children.len(), 1);
        assert_eq!(proj.children[0].path, "Projects/2026");
        assert_eq!(proj.children[0].unread, 2);
    }
}
