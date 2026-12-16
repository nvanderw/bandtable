import { identifierCaseRule } from "./identifier-case.rule.ts";
import { testOxlintRule } from "./test.utils.ts";

testOxlintRule("project/identifier-case", identifierCaseRule, {
  valid: [
    {
      name: "allows strict PascalCase classes, interfaces, type aliases, and T-prefixed type parameters",
      code: `
        interface ScoreEntry<TValue> {
          value: TValue;
        }
        type PitchTuple = [number, number, number];
        class PianoRollController<TItem> {}
      `,
    },
    {
      name: "allows UPPER_CASE top-level primitive, bitwise, binary, Math, and as-const constants",
      code: `
        const MAX_VOICES = 16;
        const MASK_BITS = ~0xff;
        const FULL_CIRCLE = Math.PI * 2;
        const KIND = "0" as const;
        const DEFAULT_A4 = 440;
        const LABEL = "Chorale";
        export const ENABLED = true;
        const INITIAL_STOPS = [1, 2, 3];
        const sendResize = (): void => {};
      `,
    },
    {
      name: "allows strictCamelCase functions, catch bindings, variables, and parameters with optional leading underscore",
      code: `
        function computeDelta(mouseX: number, _unusedEvent: Event): number {
          const nextRow1 = mouseX + 1;
          const [_skipped, secondValue] = [1, 2];
          try {
            return nextRow1 + secondValue;
          } catch (_ignoredError) {
            return 0;
          }
        }
      `,
    },
    {
      name: "allows strictCamelCase members and private identifiers without trailing underscores",
      code: `
        class Swatch {
          #bgColor = "#000000";
          public updateSwatch(): void {
            void this.#bgColor;
          }
        }
        const proxy = { "/api": "http://127.0.0.1:3000", changeOrigin: true };
      `,
    },
  ],
  invalid: [
    {
      name: "rejects non-PascalCase or acronym-heavy class, interface, and type parameter names",
      code: "class score_client {} interface badInterface {} class ASTNode<HTMLItem> {}",
      errors: [
        { message: /Type or class 'score_client' must use strict PascalCase/u },
        { message: /Type or class 'badInterface' must use strict PascalCase/u },
        { message: /Type or class 'ASTNode' must use strict PascalCase/u },
        { message: /Type parameter 'HTMLItem' must use strict PascalCase/u },
      ],
    },
    {
      name: "rejects non-UPPER_CASE top-level primitive, bitwise, binary, Math, and const-asserted constants",
      code: "const defaultVoices = 16; const maskBits = ~0xff; const fullTurn = Math.PI * 2; const tag = '0' as const;",
      errors: [
        { message: /Top-level primitive constant 'defaultVoices' must use UPPER_CASE/u },
        { message: /Top-level primitive constant 'maskBits' must use UPPER_CASE/u },
        { message: /Top-level primitive constant 'fullTurn' must use UPPER_CASE/u },
        { message: /Top-level primitive constant 'tag' must use UPPER_CASE/u },
      ],
    },
    {
      name: "rejects consecutive uppercase acronyms in functions, function expressions, parameters, and catch clauses",
      code: `
        function parseHTML(targetURL: string): void {
          const formatJSON = function serializeXML(): void {};
          try {
            const httpURL = targetURL;
            void formatJSON;
            void httpURL;
          } catch (HTTP_ERR) {
            void HTTP_ERR;
          }
        }
      `,
      errors: [
        { message: /Function 'parseHTML' must use strictCamelCase/u },
        { message: /Parameter 'targetURL' must use strictCamelCase/u },
        { message: /Variable 'formatJSON' must use strictCamelCase/u },
        { message: /Function 'serializeXML' must use strictCamelCase/u },
        { message: /Variable 'httpURL' must use strictCamelCase/u },
        { message: /Parameter 'HTTP_ERR' must use strictCamelCase/u },
      ],
    },
    {
      name: "rejects static class properties and methods",
      code: "class Swatch { public static readonly MAX_COUNT = 10; public static reset(): void {} }",
      errors: [{ message: /Static member 'MAX_COUNT' is forbidden/u }, { message: /Static member 'reset' is forbidden/u }],
    },
    {
      name: "rejects snake_case and trailing-underscore members",
      code: "class Swatch { #bad_name = 1; public trailing_(): void {} }",
      errors: [
        { message: /Member 'bad_name' must use strictCamelCase/u },
        { message: /Member 'trailing_' must use strictCamelCase/u },
      ],
    },
    {
      name: "rejects snake_case and PascalCase object literal properties",
      code: "const options = { drop_console: true }; const visitors = { CallExpression(): void {} };",
      errors: [
        { message: /Member 'drop_console' must use strictCamelCase/u },
        { message: /Member 'CallExpression' must use strictCamelCase/u },
      ],
    },
  ],
});
