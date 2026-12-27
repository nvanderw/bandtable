//! `cargo xtask release`: checks the tree, builds the module and the package, and makes the two tags
//! of one release: `vX.Y.Z` on the commit the crates are taken from, and `web-vX.Y.Z` on a commit
//! whose tree is the built package and nothing else (docs/workspace.md, "Releases"). It pushes
//! nothing: the tags are pushed by hand, once looked at.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::manifest;
use crate::check::{self, Target};
use crate::{wasm, workspace};

/// The scripts of `web/package.json` that write `web/dist/` beside the module: the library and its
/// declarations by tsc, and the worklet file by Vite.
const BUILD_SCRIPTS: [&str; 2] = ["build:library", "build:worklet"];

/// Makes the release of the version both manifests name.
pub(crate) fn run() -> Result<(), String> {
    let root = workspace::root()?;
    let version = agreed_version(&root)?;
    let tags = [format!("v{version}"), format!("web-v{version}")];
    refuse_dirty_tree(&root)?;
    for tag in &tags {
        refuse_existing_tag(&root, tag)?;
    }
    check::run(Target::All)?;
    let package = build_package(&root)?;
    let package_commit = commit_package(&root, &package, &version)?;
    let [source_tag, package_tag] = &tags;
    git_output(
        &root,
        &["tag", "-a", source_tag, "-m", &format!("bandtable {version}"), "HEAD"],
    )?;
    git_output(
        &root,
        &[
            "tag",
            "-a",
            package_tag,
            "-m",
            &format!("bandtable {version}, the built package"),
            &package_commit,
        ],
    )?;
    println!("xtask: release: tagged {source_tag} (HEAD) and {package_tag} ({package_commit})");
    println!("xtask: release: push them with `git push origin {source_tag} {package_tag}`");
    Ok(())
}

/// The version of the root `Cargo.toml`, if `web/package.json` names the same one.
fn agreed_version(root: &Path) -> Result<String, String> {
    let cargo = manifest::cargo_version(&read(&root.join("Cargo.toml"))?)?;
    let package = manifest::package_version(&read(&root.join("web").join("package.json"))?)?;
    if cargo != package {
        return Err(format!(
            "`release` refused: Cargo.toml is at {cargo} and web/package.json at {package}; one release has one version"
        ));
    }
    if !manifest::is_release_version(&cargo) {
        return Err(format!("`release` refused: {cargo} is not a version X.Y.Z"));
    }
    Ok(cargo)
}

fn refuse_dirty_tree(root: &Path) -> Result<(), String> {
    let status = git_output(root, &["status", "--porcelain"])?;
    if status.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "`release` refused: the tree has changes that are not committed:\n{status}"
        ))
    }
}

fn refuse_existing_tag(root: &Path, tag: &str) -> Result<(), String> {
    let exists = git(root)
        .args(["rev-parse", "--quiet", "--verify", &format!("refs/tags/{tag}")])
        .stdout(Stdio::null())
        .status()
        .map_err(|error| format!("failed to start git: {error}"))?
        .success();
    if exists {
        Err(format!("`release` refused: the tag {tag} exists already"))
    } else {
        Ok(())
    }
}

/// Builds `web/dist/` from nothing and lays the package out in a directory of its own under the
/// target directory with the license and notices for the code shipped in the module.
fn build_package(root: &Path) -> Result<PathBuf, String> {
    let dist = root.join("web").join("dist");
    remove_if_present(&dist)?;
    wasm::run()?;
    for script in BUILD_SCRIPTS {
        println!("xtask: release: npm run {script}");
        let built = Command::new(if cfg!(windows) { "npm.cmd" } else { "npm" })
            .current_dir(root.join("web"))
            .args(["run", script])
            .status()
            .map_err(|error| format!("failed to start npm: {error}"))?
            .success();
        if !built {
            return Err(format!("`release` failed: `npm run {script}` did not succeed"));
        }
    }
    let package = workspace::target_directory(root).join("release-package");
    remove_if_present(&package)?;
    copy_tree(&dist, &package.join("dist"))?;
    let manifest = manifest::packaged_manifest(&read(&root.join("web").join("package.json"))?)?;
    write(&package.join("package.json"), &manifest)?;
    for (dir, file) in [("", "README.md"), ("", "LICENSE"), ("web", "THIRD-PARTY-NOTICES.txt")] {
        std::fs::copy(root.join(dir).join(file), package.join(file))
            .map_err(|error| format!("cannot copy {file}: {error}"))?;
    }
    Ok(package)
}

/// A commit, child of `HEAD`, whose tree is exactly `package`: written through an index of its own,
/// so neither the repository's index nor its working tree is touched.
fn commit_package(root: &Path, package: &Path, version: &str) -> Result<String, String> {
    let index = workspace::target_directory(root).join("release-package.index");
    remove_if_present(&index)?;
    let git_dir = git_output(root, &["rev-parse", "--absolute-git-dir"])?;
    let staged = Command::new("git")
        .current_dir(package)
        .env("GIT_DIR", &git_dir)
        .env("GIT_WORK_TREE", package)
        .env("GIT_INDEX_FILE", &index)
        .args(["add", "--all", "."])
        .status()
        .map_err(|error| format!("failed to start git: {error}"))?
        .success();
    if !staged {
        return Err("`release` failed: `git add` of the package did not succeed".to_owned());
    }
    let tree = git(root)
        .env("GIT_INDEX_FILE", &index)
        .arg("write-tree")
        .output()
        .map_err(|error| format!("failed to start git: {error}"))?;
    let tree = String::from_utf8_lossy(&tree.stdout).trim().to_owned();
    remove_if_present(&index)?;
    if tree.is_empty() {
        return Err("`release` failed: `git write-tree` gave no tree".to_owned());
    }
    let message = format!("bandtable {version}, the built package\n\nThe npm package of v{version}, built from that commit.");
    git_output(root, &["commit-tree", &tree, "-p", "HEAD", "-m", &message])
}

fn git(root: &Path) -> Command {
    let mut command = Command::new("git");
    command.arg("-C").arg(root);
    command
}

/// Runs `git <args>` and gives its standard output, trimmed.
fn git_output(root: &Path, args: &[&str]) -> Result<String, String> {
    let output = git(root)
        .args(args)
        .output()
        .map_err(|error| format!("failed to start git: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "`git {}` failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|error| format!("cannot create {}: {error}", to.display()))?;
    for entry in std::fs::read_dir(from).map_err(|error| format!("cannot read {}: {error}", from.display()))? {
        let path = entry.map_err(|error| format!("cannot read entry: {error}"))?.path();
        let Some(name) = path.file_name() else {
            continue;
        };
        if path.is_dir() {
            copy_tree(&path, &to.join(name))?;
        } else {
            std::fs::copy(&path, to.join(name)).map_err(|error| format!("cannot copy {}: {error}", path.display()))?;
        }
    }
    Ok(())
}

fn remove_if_present(path: &Path) -> Result<(), String> {
    let removed = if path.is_dir() {
        std::fs::remove_dir_all(path)
    } else if path.exists() {
        std::fs::remove_file(path)
    } else {
        return Ok(());
    };
    removed.map_err(|error| format!("cannot remove {}: {error}", path.display()))
}

fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|error| format!("cannot read {}: {error}", path.display()))
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    std::fs::write(path, text).map_err(|error| format!("cannot write {}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_build_scripts_exist_and_the_manifests_agree() {
        let root = workspace::root().unwrap();
        let package = read(&root.join("web").join("package.json")).unwrap();
        let packaged = manifest::packaged_manifest(&package).unwrap();
        assert!(packaged.contains(r#""license": "MIT""#));
        for script in BUILD_SCRIPTS {
            assert!(
                package.contains(&format!("\"{script}\":")),
                "web/package.json has no `{script}` script"
            );
        }
        assert!(agreed_version(&root).is_ok());
    }
}
