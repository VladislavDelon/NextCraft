//! Intelligent caching system for NextCraft Launcher
//! Reduces redundant file I/O, network requests, and serialization overhead

use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

/// Cache entry with expiration time
#[derive(Clone)]
struct CacheEntry<T> {
    value: T,
    created_at: Instant,
    ttl: Duration,
}

impl<T> CacheEntry<T> {
    fn new(value: T, ttl: Duration) -> Self {
        Self {
            value,
            created_at: Instant::now(),
            ttl,
        }
    }

    fn is_expired(&self) -> bool {
        self.created_at.elapsed() > self.ttl
    }
}

/// Global cache manager with type-safe access
pub struct CacheManager {
    instances: Arc<RwLock<HashMap<String, CacheEntry<String>>>>,
    java_info: Arc<RwLock<HashMap<String, CacheEntry<String>>>>,
    system_info: Arc<RwLock<Option<CacheEntry<String>>>>,
    worlds: Arc<RwLock<HashMap<String, CacheEntry<String>>>>,
    mods: Arc<RwLock<HashMap<String, CacheEntry<String>>>>,
    modrinth_search: Arc<RwLock<HashMap<String, CacheEntry<String>>>>,
}

impl CacheManager {
    pub fn new() -> Self {
        Self {
            instances: Arc::new(RwLock::new(HashMap::new())),
            java_info: Arc::new(RwLock::new(HashMap::new())),
            system_info: Arc::new(RwLock::new(None)),
            worlds: Arc::new(RwLock::new(HashMap::new())),
            mods: Arc::new(RwLock::new(HashMap::new())),
            modrinth_search: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Invalidate all caches (call after data modifications)
    pub fn invalidate_all(&self) {
        self.instances.write().unwrap().clear();
        self.java_info.write().unwrap().clear();
        *self.system_info.write().unwrap() = None;
        self.worlds.write().unwrap().clear();
        self.mods.write().unwrap().clear();
        self.modrinth_search.write().unwrap().clear();
    }

    /// Invalidate instance-related caches
    pub fn invalidate_instances(&self) {
        self.instances.write().unwrap().clear();
        self.worlds.write().unwrap().clear();
        self.mods.write().unwrap().clear();
    }

    /// Invalidate Java cache
    pub fn invalidate_java(&self) {
        self.java_info.write().unwrap().clear();
    }

    /// Get or compute cached value with generic TTL
    fn get_or_compute<F>(
        cache: &RwLock<HashMap<String, CacheEntry<String>>>,
        key: &str,
        ttl: Duration,
        compute: F,
    ) -> Result<String, String>
    where
        F: FnOnce() -> Result<String, String>,
    {
        // Try to get from cache
        {
            let read = cache.read().unwrap();
            if let Some(entry) = read.get(key) {
                if !entry.is_expired() {
                    return Ok(entry.value.clone());
                }
            }
        }

        // Compute new value
        let value = compute()?;

        // Store in cache
        let entry = CacheEntry::new(value.clone(), ttl);
        let mut write = cache.write().unwrap();
        write.insert(key.to_string(), entry);

        Ok(value)
    }

    /// Get or compute cached value for single-value cache
    fn get_or_compute_single<F>(
        cache: &RwLock<Option<CacheEntry<String>>>,
        ttl: Duration,
        compute: F,
    ) -> Result<String, String>
    where
        F: FnOnce() -> Result<String, String>,
    {
        // Try to get from cache
        {
            let read = cache.read().unwrap();
            if let Some(entry) = read.as_ref() {
                if !entry.is_expired() {
                    return Ok(entry.value.clone());
                }
            }
        }

        // Compute new value
        let value = compute()?;

        // Store in cache
        let entry = CacheEntry::new(value.clone(), ttl);
        *cache.write().unwrap() = Some(entry);

        Ok(value)
    }

    // --- Instance cache (TTL: 30 seconds) ---
    pub fn get_instances<F>(&self, key: &str, compute: F) -> Result<String, String>
    where
        F: FnOnce() -> Result<String, String>,
    {
        Self::get_or_compute(&self.instances, key, Duration::from_secs(30), compute)
    }

    // --- Java info cache (TTL: 5 minutes - Java doesn't change often) ---
    pub fn get_java_info<F>(&self, key: &str, compute: F) -> Result<String, String>
    where
        F: FnOnce() -> Result<String, String>,
    {
        Self::get_or_compute(&self.java_info, key, Duration::from_secs(300), compute)
    }

    // --- System info cache (TTL: 10 minutes - hardware doesn't change) ---
    pub fn get_system_info<F>(&self, compute: F) -> Result<String, String>
    where
        F: FnOnce() -> Result<String, String>,
    {
        Self::get_or_compute_single(&self.system_info, Duration::from_secs(600), compute)
    }

    // --- Worlds cache (TTL: 20 seconds) ---
    pub fn get_worlds<F>(&self, key: &str, compute: F) -> Result<String, String>
    where
        F: FnOnce() -> Result<String, String>,
    {
        Self::get_or_compute(&self.worlds, key, Duration::from_secs(20), compute)
    }

    // --- Mods cache (TTL: 15 seconds) ---
    pub fn get_mods<F>(&self, key: &str, compute: F) -> Result<String, String>
    where
        F: FnOnce() -> Result<String, String>,
    {
        Self::get_or_compute(&self.mods, key, Duration::from_secs(15), compute)
    }

    // --- Modrinth search cache (TTL: 5 minutes) ---
    pub fn get_modrinth_search<F>(&self, key: &str, compute: F) -> Result<String, String>
    where
        F: FnOnce() -> Result<String, String>,
    {
        Self::get_or_compute(&self.modrinth_search, key, Duration::from_secs(300), compute)
    }
}

impl Default for CacheManager {
    fn default() -> Self {
        Self::new()
    }
}
