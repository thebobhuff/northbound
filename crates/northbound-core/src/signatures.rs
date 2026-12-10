//! Email signatures. Multiple named signatures PER ACCOUNT; each account has
//! one default. Signatures are HTML. Storage: the store settings table holds
//! the working copy (JSON), and the canonical home is the Drive-backed
//! Settings document (its `## Signatures` section, keys `account/name`) —
//! never a local-only file, per the settings architecture. No secrets here.

use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::store::Store;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Signature {
    pub account_id: String,
    pub name: String,
    pub html: String,
    pub is_default: bool,
}

pub type SignatureBook = BTreeMap<String, Vec<Signature>>; // account_id -> sigs

impl Store {
    pub fn signature_book(&self) -> Result<SignatureBook> {
        Ok(self
            .get_setting("signatures")?
            .and_then(|j| serde_json::from_str(&j).ok())
            .unwrap_or_default())
    }

    fn save_signature_book(&self, book: &SignatureBook) -> Result<()> {
        self.set_setting("signatures", &serde_json::to_string(book)?)
    }

    pub fn list_signatures(&self, account_id: Option<&str>) -> Result<Vec<Signature>> {
        let book = self.signature_book()?;
        Ok(match account_id {
            Some(a) => book.get(a).cloned().unwrap_or_default(),
            None => book.values().flatten().cloned().collect(),
        })
    }

    pub fn get_signature(&self, account_id: &str, name: &str) -> Result<Option<Signature>> {
        Ok(self
            .list_signatures(Some(account_id))?
            .into_iter()
            .find(|s| s.name.eq_ignore_ascii_case(name)))
    }

    /// The account's default signature, if any.
    pub fn default_signature(&self, account_id: &str) -> Result<Option<Signature>> {
        let sigs = self.list_signatures(Some(account_id))?;
        Ok(sigs.iter().find(|s| s.is_default).cloned().or_else(|| sigs.into_iter().next()))
    }

    /// Create or replace a signature. `make_default` promotes it (demoting
    /// the account's other signatures). The first signature for an account
    /// becomes its default automatically.
    pub fn set_signature(&self, sig: Signature, make_default: bool) -> Result<Signature> {
        let mut book = self.signature_book()?;
        let list = book.entry(sig.account_id.clone()).or_default();
        let first = list.is_empty();
        if make_default || first {
            for s in list.iter_mut() {
                s.is_default = false;
            }
        }
        let mut sig = sig;
        if make_default || first {
            sig.is_default = true;
        }
        if let Some(existing) = list.iter_mut().find(|s| s.name.eq_ignore_ascii_case(&sig.name)) {
            let keep_default = existing.is_default && !sig.is_default;
            *existing = sig.clone();
            if keep_default {
                existing.is_default = true;
                sig.is_default = true;
            }
        } else {
            list.push(sig.clone());
        }
        self.save_signature_book(&book)?;
        Ok(sig)
    }

    pub fn delete_signature(&self, account_id: &str, name: &str) -> Result<bool> {
        let mut book = self.signature_book()?;
        let mut changed = false;
        if let Some(list) = book.get_mut(account_id) {
            let before = list.len();
            list.retain(|s| !s.name.eq_ignore_ascii_case(name));
            changed = list.len() != before;
            // if the default was deleted, promote the first remaining
            if changed && !list.is_empty() && !list.iter().any(|s| s.is_default) {
                list[0].is_default = true;
            }
        }
        if changed {
            self.save_signature_book(&book)?;
        }
        Ok(changed)
    }
}
