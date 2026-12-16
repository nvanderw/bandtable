//! The release's reading of the two manifests: the version in each, which must agree, and the
//! `package.json` of the built package, which is `web/package.json` without what only building needs.
//!
//! Plain text, not a JSON or TOML parser: both files are formatted by the checks (`tombi`, `oxfmt`),
//! so a member is one line, or a block that opens and closes at two spaces of indent.

/// The version of `[workspace.package]` in the root `Cargo.toml`, which every crate inherits.
pub(super) fn cargo_version(cargo_toml: &str) -> Result<String, String> {
    let mut in_package = false;
    for line in cargo_toml.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_package = line == "[workspace.package]";
            continue;
        }
        if in_package && let Some(value) = line.strip_prefix("version = ") {
            return quoted(value).ok_or_else(|| format!("Cargo.toml: cannot read the version in `{line}`"));
        }
    }
    Err("Cargo.toml: `[workspace.package]` has no version".to_owned())
}

/// The top-level `"version"` of `web/package.json`.
pub(super) fn package_version(package_json: &str) -> Result<String, String> {
    package_json
        .lines()
        .find_map(|line| line.strip_prefix("  \"version\": "))
        .and_then(|value| quoted(value.trim_end_matches(',')))
        .ok_or_else(|| "web/package.json has no top-level \"version\"".to_owned())
}

/// Whether `version` is three dot-separated numbers, as a tag `vX.Y.Z` needs.
pub(super) fn is_release_version(version: &str) -> bool {
    let parts: Vec<&str> = version.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
}

/// The members of `web/package.json` that the built package must not carry: npm builds a git
/// dependency that has a `build` script, which the package's consumers cannot do, and its
/// development tools are no concern of theirs.
const BUILD_ONLY: [&str; 2] = ["scripts", "devDependencies"];

/// `web/package.json` without the members of [`BUILD_ONLY`], for the tree of a `web-v…` tag.
pub(super) fn packaged_manifest(package_json: &str) -> Result<String, String> {
    let mut kept: Vec<&str> = Vec::new();
    let mut skipping = false;
    for line in package_json.lines() {
        if skipping {
            skipping = line != "  }," && line != "  }";
            continue;
        }
        if BUILD_ONLY
            .iter()
            .any(|member| line.starts_with(&format!("  \"{member}\": {{")))
        {
            skipping = !line.ends_with("},") && !line.ends_with('}');
            continue;
        }
        kept.push(line);
    }
    if skipping {
        return Err("web/package.json: a member to drop is not closed".to_owned());
    }
    let Some((closing, members)) = kept.split_last() else {
        return Err("web/package.json is empty".to_owned());
    };
    let mut out = String::new();
    for (index, line) in members.iter().enumerate() {
        let last = index.checked_add(1) == Some(members.len());
        out.push_str(if last { line.trim_end_matches(',') } else { line });
        out.push('\n');
    }
    out.push_str(closing);
    out.push('\n');
    Ok(out)
}

/// The text between the double quotes of `"…"`.
fn quoted(value: &str) -> Option<String> {
    value
        .trim()
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PACKAGE: &str = r#"{
  "name": "bandtable",
  "version": "0.1.0",
  "files": [
    "dist"
  ],
  "exports": {
    ".": "./dist/bandtable.js"
  },
  "scripts": {
    "build": "tsc"
  },
  "devDependencies": {
    "vite": "8.3.8"
  }
}
"#;

    #[test]
    fn the_cargo_version_is_the_workspace_package_one() {
        let toml = "[workspace]\nmembers = []\n\n[workspace.package]\nedition = \"2024\"\nversion = \"0.1.0\"\n\n\
                    [workspace.dependencies]\nlibm = { version = \"0.2.16\" }\n";
        assert_eq!(cargo_version(toml), Ok("0.1.0".to_owned()));
        assert!(cargo_version("[workspace.dependencies]\nversion = \"1.0.0\"\n").is_err());
    }

    #[test]
    fn the_package_version_is_the_top_level_one() {
        assert_eq!(package_version(PACKAGE), Ok("0.1.0".to_owned()));
        assert!(package_version("{\n  \"dependencies\": {\n    \"version\": \"1.0.0\"\n  }\n}\n").is_err());
    }

    #[test]
    fn a_release_version_is_three_numbers() {
        assert!(is_release_version("0.1.0"));
        assert!(is_release_version("12.0.3"));
        assert!(!is_release_version("0.1"));
        assert!(!is_release_version("0.1.0-rc.1"));
        assert!(!is_release_version("0..1"));
    }

    #[test]
    fn the_packaged_manifest_drops_the_scripts_and_the_tools() {
        let packaged = packaged_manifest(PACKAGE).unwrap();
        assert_eq!(
            packaged,
            "{\n  \"name\": \"bandtable\",\n  \"version\": \"0.1.0\",\n  \"files\": [\n    \"dist\"\n  ],\n  \
             \"exports\": {\n    \".\": \"./dist/bandtable.js\"\n  }\n}\n"
        );
    }

    #[test]
    fn a_member_left_open_is_an_error() {
        assert!(packaged_manifest("{\n  \"scripts\": {\n    \"build\": \"tsc\"\n").is_err());
    }
}
