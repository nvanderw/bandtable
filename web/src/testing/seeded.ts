// A small seeded generator for property tests. `fast-check` is not approved (docs/dependencies.md), and
// the tests only need reproducible numbers: the same seed gives the same sequence on every
// platform. This is SplitMix64's 32-bit sibling (mulberry32), which is enough for test data.

export class Seeded {
  private state: number;

  constructor(seed: number) {
    this.state = seed >>> 0;
  }

  /** The next float in [0, 1). */
  public next(): number {
    this.state = (this.state + 0x6d2b79f5) >>> 0;
    let t = this.state;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  }

  /** A float in [low, high). */
  public between(low: number, high: number): number {
    return low + this.next() * (high - low);
  }

  /** An integer in [low, high], both included. */
  public integer(low: number, high: number): number {
    return low + Math.floor(this.next() * (high - low + 1));
  }
}

/** Runs `property` on `cases` values from `generate`, each with its own seed, so a failure names it. */
export function check<T>(cases: number, generate: (random: Seeded) => T, property: (value: T) => void): void {
  for (let seed = 1; seed <= cases; seed += 1) {
    const value = generate(new Seeded(seed));
    try {
      property(value);
    } catch (error) {
      throw new Error(`property failed for seed ${String(seed)}: ${JSON.stringify(value)}`, {
        cause: error,
      });
    }
  }
}
