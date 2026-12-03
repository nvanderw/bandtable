import { describe, expect, it } from "vitest";

import { Seeded } from "./seeded.ts";

describe("Seeded", () => {
  it("gives the same sequence for the same seed", () => {
    const first = new Seeded(42);
    const second = new Seeded(42);
    for (let index = 0; index < 100; index += 1) {
      expect(first.next()).toBe(second.next());
    }
  });

  it("matches the reference values of mulberry32 for seed 1", () => {
    // From the published one-function reference implementation of mulberry32, run separately.
    const random = new Seeded(1);
    expect(random.next()).toBe(0.627_073_940_588_161_3);
    expect(random.next()).toBe(0.002_735_721_180_215_478);
    expect(random.next()).toBe(0.527_447_039_959_952_2);
  });

  it("stays inside its bounds", () => {
    const random = new Seeded(7);
    for (let index = 0; index < 1000; index += 1) {
      const value = random.next();
      expect(value).toBeGreaterThanOrEqual(0);
      expect(value).toBeLessThan(1);
      const whole = random.integer(3, 5);
      expect([3, 4, 5]).toContain(whole);
    }
  });
});
