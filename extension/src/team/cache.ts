// The team notes cache of the worker (no Chrome here: the store is given). An MV3 worker stops after 30 s idle, so a
// memory cache alone makes every navigation after a pause list the bucket again: entries also live in a persistent
// store (IndexedDB in the worker, background/idb.ts), partitioned by Hugging Face account, bucket, protocol version and
// repository. Within its TTL an entry is served from memory or the store with no request; concurrent reads of the same
// key share one load; `fresh` (Refresh) skips the TTL. Tested in tests/teamCache.test.ts.

/** A persistent key-value store (IndexedDB in the worker, a Map in tests). */
export interface Store {
  get<T>(key: string): Promise<T | undefined>;
  set(key: string, value: unknown): Promise<void>;
  /** Removes every key that starts with `prefix` (all keys for ""). */
  clear(prefix: string): Promise<void>;
}

/** Pure: the partition of an account, a bucket and a repository (lowercase), protocol v1. */
export const partition = (hf: string, bucket: string, repo: string) => `${hf}|${bucket}|v1|${repo.toLowerCase()}`;

type Stamped<T> = { at: number; value: T };

export class Cache {
  private memory = new Map<string, Stamped<unknown>>();
  private inflight = new Map<string, Promise<unknown>>();
  constructor(private store: Store, private now: () => number = Date.now) {}

  /** The value of `key` when it is younger than `ttl` (memory, then the store), else null. */
  async peek<T>(key: string, ttl: number): Promise<T | null> {
    const m = this.memory.get(key) as Stamped<T> | undefined;
    if (m && this.now() - m.at < ttl) return m.value;
    const s = await this.store.get<Stamped<T>>(key).catch(() => undefined);
    if (s && this.now() - s.at < ttl) { this.memory.set(key, s); return s.value; }
    return null;
  }

  async put<T>(key: string, value: T): Promise<void> {
    const v = { at: this.now(), value };
    this.memory.set(key, v);
    await this.store.set(key, v).catch(() => undefined);
  }

  /** The cached value within `ttl`, else `load()`'s (kept when `keep` says so at its end: a disconnect meanwhile
   * keeps nothing). Concurrent calls for the same key share one load. */
  async get<T>(key: string, ttl: number, fresh: boolean, load: () => Promise<T>, keep: () => boolean = () => true): Promise<T> {
    if (!fresh) {
      const hit = await this.peek<T>(key, ttl);
      if (hit !== null) return hit;
    }
    const running = this.inflight.get(key) as Promise<T> | undefined;
    if (running) return running;
    const p = load().then(async (v) => { if (keep()) await this.put(key, v); return v; }).finally(() => this.inflight.delete(key));
    this.inflight.set(key, p);
    return p;
  }

  /** Forgets `key` (after a write: the next read lists again). */
  async drop(key: string): Promise<void> {
    this.memory.delete(key);
    await this.store.set(key, undefined).catch(() => undefined);
  }

  /** Forgets everything under `prefix` (all of it for ""): disconnect, sign-out, a refused read. */
  async clear(prefix = ""): Promise<void> {
    for (const k of [...this.memory.keys()]) if (k.startsWith(prefix)) this.memory.delete(k);
    this.inflight.clear();
    await this.store.clear(prefix).catch(() => undefined);
  }
}

/** A Store in memory (tests, and the worker when IndexedDB is unavailable). */
export class MemoryStore implements Store {
  map = new Map<string, unknown>();
  async get<T>(key: string) { return this.map.get(key) as T | undefined; }
  async set(key: string, value: unknown) { if (value === undefined) this.map.delete(key); else this.map.set(key, structuredClone(value)); }
  async clear(prefix: string) { for (const k of [...this.map.keys()]) if (k.startsWith(prefix)) this.map.delete(k); }
}
