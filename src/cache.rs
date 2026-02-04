use serde_json::Value;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Simple TTL cache for API responses
#[derive(Debug)]
pub struct Cache {
    data: HashMap<String, (Value, Instant, Duration)>,
}

impl Cache {
    pub fn new() -> Self {
        Self {
            data: HashMap::new(),
        }
    }

    /// Get value from cache if not expired
    pub fn get(&self, key: &str) -> Option<&Value> {
        if let Some((value, timestamp, ttl)) = self.data.get(key) {
            if timestamp.elapsed() < *ttl {
                return Some(value);
            }
        }
        None
    }

    /// Insert value into cache with TTL
    pub fn insert(&mut self, key: String, value: Value, ttl: Duration) {
        self.data.insert(key, (value, Instant::now(), ttl));
    }

    /// Clear expired entries
    pub fn cleanup(&mut self) {
        let now = Instant::now();
        self.data
            .retain(|_, (_, timestamp, ttl)| now.duration_since(*timestamp) < *ttl);
    }

    /// Get cache stats
    pub fn stats(&self) -> (usize, usize) {
        let total = self.data.len();
        let valid = self
            .data
            .values()
            .filter(|(_, ts, ttl)| ts.elapsed() < *ttl)
            .count();
        (valid, total)
    }
}

impl Default for Cache {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cache_basic() {
        let mut cache = Cache::new();
        let value = serde_json::json!({"test": "value"});

        cache.insert("key1".to_string(), value.clone(), Duration::from_secs(60));

        assert!(cache.get("key1").is_some());
        assert_eq!(cache.get("key1").unwrap(), &value);
        assert!(cache.get("nonexistent").is_none());
    }

    #[test]
    fn test_cache_expiration() {
        let mut cache = Cache::new();
        let value = serde_json::json!({"test": "value"});

        cache.insert("key1".to_string(), value, Duration::from_millis(1));

        // Should exist immediately
        assert!(cache.get("key1").is_some());

        // Wait for expiration
        std::thread::sleep(Duration::from_millis(10));

        // Should be expired now
        assert!(cache.get("key1").is_none());
    }

    #[test]
    fn test_cache_cleanup() {
        let mut cache = Cache::new();

        cache.insert(
            "key1".to_string(),
            serde_json::json!(1),
            Duration::from_millis(1),
        );
        cache.insert(
            "key2".to_string(),
            serde_json::json!(2),
            Duration::from_secs(60),
        );

        std::thread::sleep(Duration::from_millis(10));

        cache.cleanup();

        assert!(cache.get("key1").is_none());
        assert!(cache.get("key2").is_some());
    }
}
