import { useCallback, useEffect, useRef, useState } from 'react';

/**
 * Simple in-memory cache for frontend
 * Reduces redundant API calls within a session
 */
class FrontendCache {
  private cache = new Map<string, { value: unknown; timestamp: number; ttl: number }>();

  get<T>(key: string, ttl = 30000): T | null {
    const entry = this.cache.get(key);
    if (!entry) return null;

    const now = Date.now();
    if (now - entry.timestamp > ttl) {
      this.cache.delete(key);
      return null;
    }

    return entry.value as T;
  }

  set<T>(key: string, value: T, ttl = 30000): void {
    this.cache.set(key, { value, timestamp: Date.now(), ttl });
  }

  invalidate(key: string): void {
    this.cache.delete(key);
  }

  invalidatePattern(pattern: string): void {
    const regex = new RegExp(pattern);
    for (const key of this.cache.keys()) {
      if (regex.test(key)) {
        this.cache.delete(key);
      }
    }
  }

  clear(): void {
    this.cache.clear();
  }
}

export const frontendCache = new FrontendCache();

/**
 * Hook for cached async operations
 */
export function useCachedAsync<T>(
  key: string,
  fetcher: () => Promise<T>,
  ttl = 30000,
  deps: unknown[] = []
): { data: T | null; loading: boolean; error: string | null; refresh: () => void } {
  const [data, setData] = useState<T | null>(() => frontendCache.get<T>(key, ttl));
  const [loading, setLoading] = useState(() => data === null);
  const [error, setError] = useState<string | null>(null);
  const fetchingRef = useRef(false);

  const refresh = useCallback(() => {
    frontendCache.invalidate(key);
    setData(null);
    setLoading(true);
    setError(null);
  }, [key]);

  useEffect(() => {
    if (fetchingRef.current) return;

    // Check cache first
    const cached = frontendCache.get<T>(key, ttl);
    if (cached) {
      setData(cached);
      setLoading(false);
      return;
    }

    fetchingRef.current = true;
    setLoading(true);
    setError(null);

    fetcher()
      .then((result) => {
        frontendCache.set(key, result, ttl);
        setData(result);
        setError(null);
      })
      .catch((err) => {
        setError(String(err));
      })
      .finally(() => {
        setLoading(false);
        fetchingRef.current = false;
      });
  }, [key, ttl, ...deps]);

  return { data, loading, error, refresh };
}

/**
 * Debounce hook for preventing rapid repeated calls
 */
export function useDebounce<T>(value: T, delay = 300): T {
  const [debouncedValue, setDebouncedValue] = useState(value);

  useEffect(() => {
    const handler = setTimeout(() => {
      setDebouncedValue(value);
    }, delay);

    return () => {
      clearTimeout(handler);
    };
  }, [value, delay]);

  return debouncedValue;
}
