import { noTypeScriptEnumRule } from "./no-ts-enum.rule.ts";
import { testOxlintRule } from "./test.utils.ts";

testOxlintRule("project/no-ts-enum", noTypeScriptEnumRule, {
  valid: [
    {
      name: "allows primitive constants and typeof union types",
      code: `
        export const JUST = "just";
        export const EQUAL = "equal";
        export type TuningKind = typeof JUST | typeof EQUAL;
      `,
    },
  ],
  invalid: [
    {
      name: "rejects standard TypeScript enums",
      code: "enum TuningKind { Just, Equal }",
      errors: [{ message: /TypeScript enums are forbidden/u }],
    },
    {
      name: "rejects const TypeScript enums",
      code: "const enum MessageKind { Play = 0 }",
      errors: [{ message: /TypeScript enums are forbidden/u }],
    },
  ],
});
