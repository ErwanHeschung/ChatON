/** An instance I know (core `network::Instance`). */
export interface Instance {
  domain: string;
  mine: boolean;
  /** My contacts there (keys). */
  people: string[];
  communities: number;
  blocked: boolean;
  reachable: boolean;
  latency_ms: number | null;
  /** NIP-11 name. */
  name: string | null;
  /** NIP-11 `relay_countries`, as its admin says (ISO 3166 alpha-2). */
  countries: string[];
}

/** My instance, as its admins see it (core `admin::AdminView`). */
export interface AdminView {
  users: number;
  voice: boolean;
  mode: 'blacklist' | 'whitelist';
  instances: string[];
  /** Blocked keys, as npubs. */
  keys: string[];
}
