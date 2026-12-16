import { identifierCaseRule } from "./identifier-case.rule.ts";
import { noJavaScriptFilesRule } from "./no-js-files.rule.ts";
import { noSideEffectAssertRule } from "./no-side-effect-assert.rule.ts";
import { noTypeScriptEnumRule } from "./no-ts-enum.rule.ts";

const projectPlugin = {
  meta: {
    name: "project",
  },
  rules: {
    "identifier-case": identifierCaseRule,
    "no-js-files": noJavaScriptFilesRule,
    "no-side-effect-assert": noSideEffectAssertRule,
    "no-ts-enum": noTypeScriptEnumRule,
  },
};

export default projectPlugin;
