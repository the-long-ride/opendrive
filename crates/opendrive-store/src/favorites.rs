//! Local, account-scoped Explorer shortcuts and virtual folders.

use crate::{Result, Store, StoreError};
use rusqlite::{params, OptionalExtension, Row};
use uuid::Uuid;

pub type FavoriteId = i64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Favorite {
    pub id: FavoriteId,
    pub parent_id: Option<FavoriteId>,
    pub name: String,
    pub target_drive_id: Option<String>,
}

impl Favorite {
    pub fn is_folder(&self) -> bool {
        self.target_drive_id.is_none()
    }

    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            parent_id: row.get(1)?,
            name: row.get(2)?,
            target_drive_id: row.get(3)?,
        })
    }
}

impl Store {
    pub fn list_favorites(&self, account: Uuid) -> Result<Vec<Favorite>> {
        let mut query = self.conn.prepare(
            "SELECT id, parent_id, name, target_drive_id FROM explorer_favorites
             WHERE account_id = ?1 ORDER BY target_drive_id IS NOT NULL, name COLLATE NOCASE, id",
        )?;
        let rows = query.query_map([account.to_string()], Favorite::from_row)?;
        rows.collect::<rusqlite::Result<_>>().map_err(Into::into)
    }

    pub fn get_favorite(&self, account: Uuid, id: FavoriteId) -> Result<Option<Favorite>> {
        self.conn
            .query_row(
                "SELECT id, parent_id, name, target_drive_id FROM explorer_favorites
             WHERE account_id = ?1 AND id = ?2",
                params![account.to_string(), id],
                Favorite::from_row,
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn create_favorite(
        &self,
        account: Uuid,
        parent: Option<FavoriteId>,
        name: &str,
        target: Option<&str>,
    ) -> Result<FavoriteId> {
        let name = valid_name(name)?;
        self.check_favorite_parent(account, parent)?;
        if target.is_some_and(str::is_empty) {
            return Err(StoreError::Db("A shortcut needs a Drive target".into()));
        }
        let rows = self.conn.execute(
            "INSERT INTO explorer_favorites (account_id, parent_id, name, target_drive_id)
             VALUES (?1, ?2, ?3, ?4) ON CONFLICT DO NOTHING",
            params![account.to_string(), parent, name, target],
        )?;
        if rows == 0 {
            return Err(StoreError::Db(
                "This item is already in that Favorites folder".into(),
            ));
        }
        Ok(self.conn.last_insert_rowid())
    }

    pub fn rename_favorite(&self, account: Uuid, id: FavoriteId, name: &str) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE explorer_favorites SET name = ?3 WHERE account_id = ?1 AND id = ?2",
            params![account.to_string(), id, valid_name(name)?],
        )? != 0)
    }

    pub fn move_favorite(
        &self,
        account: Uuid,
        id: FavoriteId,
        parent: Option<FavoriteId>,
    ) -> Result<bool> {
        self.check_favorite_parent(account, parent)?;
        let rows = self.conn.execute(
            "WITH RECURSIVE subtree(id) AS (
                SELECT ?2
                UNION ALL
                SELECT f.id FROM explorer_favorites f JOIN subtree s ON f.parent_id = s.id
                WHERE f.account_id = ?1
             )
             UPDATE explorer_favorites SET parent_id = ?3
             WHERE account_id = ?1 AND id = ?2
               AND (?3 IS NULL OR ?3 NOT IN (SELECT id FROM subtree))",
            params![account.to_string(), id, parent],
        )?;
        if rows == 0 && self.get_favorite(account, id)?.is_some() {
            return Err(StoreError::Db(
                "A Favorites folder cannot contain itself".into(),
            ));
        }
        Ok(rows != 0)
    }

    pub fn remove_favorite(&self, account: Uuid, id: FavoriteId) -> Result<bool> {
        Ok(self.conn.execute(
            "DELETE FROM explorer_favorites WHERE account_id = ?1 AND id = ?2",
            params![account.to_string(), id],
        )? != 0)
    }

    pub fn move_favorites(
        &self,
        account: Uuid,
        ids: &[FavoriteId],
        parent: Option<FavoriteId>,
    ) -> Result<()> {
        self.mutate_favorites(ids, |id| self.move_favorite(account, id, parent))
    }

    pub fn remove_favorites(&self, account: Uuid, ids: &[FavoriteId]) -> Result<()> {
        self.mutate_favorites(ids, |id| self.remove_favorite(account, id))
    }

    fn mutate_favorites(
        &self,
        ids: &[FavoriteId],
        mut change: impl FnMut(FavoriteId) -> Result<bool>,
    ) -> Result<()> {
        let transaction = self.conn.unchecked_transaction()?;
        for &id in ids {
            if !change(id)? {
                return Err(StoreError::Db("Favorite not found".into()));
            }
        }
        transaction.commit()?;
        Ok(())
    }

    fn check_favorite_parent(&self, account: Uuid, parent: Option<FavoriteId>) -> Result<()> {
        if let Some(parent) = parent {
            if self
                .get_favorite(account, parent)?
                .is_none_or(|parent| !parent.is_folder())
            {
                return Err(StoreError::Db("Favorites folder not found".into()));
            }
        }
        Ok(())
    }
}

fn valid_name(name: &str) -> Result<&str> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 255 || name.chars().any(char::is_control) {
        return Err(StoreError::Db(
            "Enter a Favorites name between 1 and 255 characters".into(),
        ));
    }
    Ok(name)
}
