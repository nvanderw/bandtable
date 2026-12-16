//! The ordered list of `cargo` check steps and the tools they need.

/// A tool that a step needs and that may not be installed.
#[derive(Debug)]
pub(super) struct Requirement {
    /// Human-readable tool name.
    pub(super) tool: &'static str,
    /// `cargo` arguments that succeed exactly when the tool is installed.
    pub(super) probe: &'static [&'static str],
    /// The command that installs it.
    pub(super) install: &'static str,
}

/// Output that must fail a step even when `cargo` exits successfully.
#[derive(Debug)]
pub(super) struct ForbiddenOutput {
    /// Text whose presence in the step's output fails the step.
    pub(super) marker: &'static str,
    /// Why this is a failure, shown to the user.
    pub(super) reason: &'static str,
}

/// One check: a `cargo` invocation.
#[derive(Debug)]
pub(super) struct Step {
    /// Short name shown in progress output and errors.
    pub(super) name: &'static str,
    /// Arguments to `cargo`.
    pub(super) args: &'static [&'static str],
    /// An optional tool the step needs.
    pub(super) requirement: Option<Requirement>,
    /// Output that fails the step regardless of the exit status.
    pub(super) forbidden_output: Option<ForbiddenOutput>,
}

/// The Rust tests. `cargo xtask soak` runs the same command round after round.
pub(super) const TEST: Step = Step {
    name: "test",
    args: &["nextest", "run", "--workspace", "--all-features"],
    requirement: Some(Requirement {
        tool: "cargo-nextest",
        probe: &["nextest", "--version"],
        install: "cargo install cargo-nextest --locked",
    }),
    forbidden_output: None,
};

/// The `cargo` steps. Order matters: cheap checks first.
pub(super) const STEPS: &[Step] = &[
    Step {
        name: "fmt",
        args: &["fmt", "--all", "--check"],
        requirement: None,
        forbidden_output: None,
    },
    Step {
        name: "clippy",
        args: &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--all-features",
            "--",
            "-D",
            "warnings",
        ],
        requirement: None,
        // A misspelled or renamed lint in `[workspace.lints]` reaches rustc as a command-line
        // lint flag. Rustc reports those as a warning that neither `-D warnings` nor
        // `unknown_lints = "deny"` can escalate, so xtask escalates it here.
        forbidden_output: Some(ForbiddenOutput {
            marker: "`#[warn(unknown_lints)]` on by default",
            reason: "a configured lint name is unknown to this toolchain (typo or renamed lint)",
        }),
    },
    TEST,
    Step {
        name: "deny",
        args: &["deny", "check"],
        requirement: Some(Requirement {
            tool: "cargo-deny",
            probe: &["deny", "--version"],
            install: "cargo install cargo-deny --locked",
        }),
        forbidden_output: None,
    },
];
