// The worker's persistent store of team notes (team/cache.ts): one IndexedDB object store of keyed values, local to
// this browser profile (never synced). Bounded: past MAX entries the oldest go. Falls back to memory when IndexedDB is
// unavailable.

import { MemoryStore, type Store } from "../team/cache";

const DB = "launchpad-team";
const OS = "kv";
const MAX = 4000;

function open(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const r = indexedDB.open(DB, 1);
    r.onupgradeneeded = () => { const os = r.result.createObjectStore(OS); os.createIndex("at", "at"); };
    r.onsuccess = () => resolve(r.result);
    r.onerror = () => reject(r.error);
  });
}

const done = (t: IDBTransaction) => new Promise<void>((resolve, reject) => { t.oncomplete = () => resolve(); t.onerror = () => reject(t.error); t.onabort = () => reject(t.error); });

export function idbStore(): Store {
  if (typeof indexedDB === "undefined") return new MemoryStore();
  let db: Promise<IDBDatabase> | null = null;
  const get = () => (db ??= open());
  let writes = 0;
  return {
    async get<T>(key: string) {
      const t = (await get()).transaction(OS, "readonly");
      const r = t.objectStore(OS).get(key);
      return new Promise<T | undefined>((resolve, reject) => { r.onsuccess = () => resolve((r.result as { v: T } | undefined)?.v); r.onerror = () => reject(r.error); });
    },
    async set(key: string, value: unknown) {
      const t = (await get()).transaction(OS, "readwrite");
      const os = t.objectStore(OS);
      if (value === undefined) os.delete(key); else os.put({ v: value, at: Date.now() }, key);
      if (++writes % 100 === 0) {
        // Keep it bounded: past MAX entries, the oldest writes go.
        const count = os.count();
        count.onsuccess = () => {
          let extra = count.result - MAX;
          if (extra <= 0) return;
          const cur = os.index("at").openKeyCursor();
          cur.onsuccess = () => { const c = cur.result; if (c && extra-- > 0) { os.delete(c.primaryKey); c.continue(); } };
        };
      }
      await done(t);
    },
    async clear(prefix: string) {
      const t = (await get()).transaction(OS, "readwrite");
      const os = t.objectStore(OS);
      if (!prefix) os.clear();
      else os.delete(IDBKeyRange.bound(prefix, `${prefix}￿`));
      await done(t);
    },
  };
}
