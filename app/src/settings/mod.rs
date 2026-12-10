//! Group settings, cached until something changes them or they are invalidated.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::store::{Flag, GroupId, GroupSettings, NumberSetting, Store, StoreError, TextSetting};

#[derive(Default)]
struct Cache {
    groups: HashMap<GroupId, Arc<GroupSettings>>,
    /// Goes up with every invalidation, so a read that started before one is not kept.
    generation: u64,
}

/// The settings of every group. Clones share one cache.
#[derive(Clone)]
pub struct Groups {
    store: Store,
    cache: Arc<Mutex<Cache>>,
}

impl Groups {
    pub fn new(store: Store) -> Self {
        Self {
            store,
            cache: Arc::default(),
        }
    }

    /// The group's settings, created with the defaults the first time the group is seen.
    /// If they cannot be read or created this is an error: nothing is assumed.
    pub async fn get(&self, group: GroupId) -> Result<Arc<GroupSettings>, StoreError> {
        let generation = {
            let cache = self.cache();
            if let Some(found) = cache.groups.get(&group) {
                return Ok(found.clone());
            }
            cache.generation
        };
        let settings = Arc::new(self.store.group_settings_or_default(group).await?);
        let mut cache = self.cache();
        if cache.generation == generation {
            cache.groups.insert(group, settings.clone());
        }
        Ok(settings)
    }

    /// Whether the database answers now, whatever is cached.
    pub async fn database_reachable(&self) -> bool {
        self.store.ping().await.is_ok()
    }

    /// Forgets a group's settings, so the next use reads them again.
    pub fn invalidate(&self, group: GroupId) {
        let mut cache = self.cache();
        cache.groups.remove(&group);
        cache.generation += 1;
    }

    // The changes below invalidate whether or not the save worked: after a failure the
    // database's value is what counts.

    pub async fn set_flag(&self, group: GroupId, flag: Flag, on: bool) -> Result<bool, StoreError> {
        let saved = self.store.set_flag(group, flag, on).await;
        self.invalidate(group);
        saved
    }

    pub async fn set_text(
        &self,
        group: GroupId,
        setting: TextSetting,
        value: &str,
    ) -> Result<bool, StoreError> {
        let saved = self.store.set_text(group, setting, value).await;
        self.invalidate(group);
        saved
    }

    pub async fn set_number(
        &self,
        group: GroupId,
        setting: NumberSetting,
        value: i32,
    ) -> Result<bool, StoreError> {
        let saved = self.store.set_number(group, setting, value).await;
        self.invalidate(group);
        saved
    }

    pub async fn set_max_attempts(
        &self,
        group: GroupId,
        limit: Option<i32>,
    ) -> Result<bool, StoreError> {
        let saved = self.store.set_max_attempts(group, limit).await;
        self.invalidate(group);
        saved
    }

    fn cache(&self) -> MutexGuard<'_, Cache> {
        // Nothing can panic while holding it, and a cache is safe to use even if it had.
        self.cache.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
