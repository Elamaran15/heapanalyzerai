# PR checks proposal (research only, 2026-10-28)

## 1. Summary
The repo is private on a personal account. GitHub's own code scanning (CodeQL), dependency review, secret scanning and push protection all require paid GitHub Code Security / Secret Protection, which the docs describe as products for organisations on Team or Enterprise (no personal-account price is published). So the plan uses only free tools that run inside our own runner and upload nothing to a third-party SaaS. Dependabot alerts and version updates are free on all plans. Actions on private repos: Free = $12/month credit (about 2,000 Linux minutes), Pro = $18 (about 3,000); Windows is $0.010/min vs Linux $0.006 (1.67x in the current price table, not 2x); cache is 10 GB per repo. Biggest wins: move everything not Windows-specific to ubuntu, add fmt/clippy, turn on cargo-deny advisories, add a heap-dump/data hygiene gate, zizmor + SHA pinning + minimal permissions, Dependabot, gitleaks. Required status checks probably need GitHub Pro (section 4).

## 2. Ranked table
Versions and dates are the latest GitHub releases fetched from the GitHub API on 2026-10-28. "Free" = works on a private personal repo with no paid plan.

| Check | Tool/action (version) | Why for us | Free on private? | Cost/min per PR | Pri |
|---|---|---|---|---|---|
| fmt + clippy `-D warnings` | `dtolnay/rust-toolchain@stable` (no tagged releases; tracks branches, so pin a SHA) + `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` | Parser of untrusted input; catches panics-by-design (unwrap, indexing) | Yes | ~3 Linux | P0 |
| cargo-deny advisories | `EmbarkStudios/cargo-deny-action@v2` (v2.1.1, 2026-07-13); drop the `licenses bans sources` argument or add `advisories` | Advisories are not checked today; RustSec DB covers it, so no separate cargo-audit | Yes | ~1 (job exists) | P0 |
| Data hygiene gate | ~15-line shell step: fail on `*.hprof`, `*.hprof.gz`, `*.phd`, `testing/dumps/`, `tools/`, `testing/fixes/`, `testing/work/`, and any file over ~5 MB, checked against the PR diff and the full tree | Heap dumps hold personal data; private local folders must never ship | Yes (no action) | <0.5 | P0 |
| Workflow security | `zizmorcore/zizmor-action@v0.8.0` (MIT, 2026-10-23) with `advanced-security: false` (log output; SARIF upload needs paid GHAS on private) | Template injection, unpinned actions, over-broad permissions, `pull_request_target` | Yes | ~0.5 | P0 |
| SHA pinning, least privilege | Pin every `uses:` to a full SHA (`actions/checkout` v7.0.1, 2026-07-20); top-level `permissions: contents: read`; `persist-credentials: false`; never `pull_request_target` | Supply chain | Yes | 0 | P0 |
| Dependabot | `.github/dependabot.yml`: cargo, npm (pnpm), github-actions; weekly, grouped, `cooldown` | Free on all plans; also bumps pinned SHAs | Yes | 0 billed | P0 |
| UI gate on Linux | `pnpm/action-setup` v6.1.0 (2026-09-05), `pnpm install --frozen-lockfile` (lockfile integrity), `pnpm build`, `pnpm test`, `pnpm licenses:check` | Same checks as now, ~40% cheaper per minute than Windows | Yes | ~3 Linux | P0 |
| Secrets scan | Run the `gitleaks` binary (MIT) directly, e.g. `gitleaks git --log-opts=<base>..<head>`. Not `gitleaks/gitleaks-action`: since v2.0.0 that action moved from MIT to its own non-OSS licence (README, checked 2026-10-28), and org-owned repos need a key | Push protection is paid, so scan PRs | Yes | ~0.5 | P1 |
| ESLint ban on HTML sinks | `eslint` + `typescript-eslint`, `no-restricted-syntax` rules for `dangerouslySetInnerHTML` / `.innerHTML` (security plugin optional, noisy); new dev deps must pass `licenses:check` | Enforces "heap content is never rendered as HTML" | Yes | ~1 | P1 |
| JS vulns | `pnpm audit --prod --audit-level high`, or `google/osv-scanner-action` v2.7.0 (2026-10-12) | Lockfile advisories | Yes | ~1 | P1 |
| Playwright + axe | Linux runner, `playwright install --with-deps chromium`, browser cache | Tests run against a dev mock, so Windows adds nothing | Yes | ~5-8 Linux | P1 |
| Windows build smoke | `pnpm tauri build --no-bundle` plus release `heapai` build on windows-latest, only for PRs touching Rust/Tauri paths and on main | Proves the embedded-UI guard and the shipped target | Yes | ~8-12 Windows | P1 |
| Rust cache | `Swatinem/rust-cache@v2` (v2.9.3, 2026-10-20) | Large saving; fits the 10 GB cache | Yes | saves minutes | P1 |
| Fuzz the HPROF parser | `cargo-fuzz` 0.13.2 (2026-06-09), nightly toolchain; targets in `crates/heap-core/fuzz`; 60 s per target on parser-touching PRs, 20-30 min nightly cron | Core risk is untrusted binary input; engine must never panic | Yes | ~3 per PR, ~30 nightly | P1 (write targets first) |
| actionlint | `rhysd/actionlint` v1.7.12 (2026-03-30) | YAML correctness; overlaps zizmor | Yes | ~0.3 | P2 |
| PR title lint | `amannn/action-semantic-pull-request@v6` (v6.1.1, 2025-08-22; slow-moving but fine) | Conventional commits already used | Yes | ~0.2 | P2 |
| Typos | `crate-ci/typos` v1.51.1 (2026-10-06) | Cheap polish | Yes | ~0.3 | P2 |

## 3. Rejected / not worth it
- **CodeQL (Rust and JS/TS):** Rust is supported (editions 2021 and 2024, stable only), but code scanning on private repos needs a GitHub Code Security licence, unavailable to a personal account at a published price. Clippy plus ESLint rules cover the gap.
- **actions/dependency-review-action** (v5.0.0): private repos need Code Security. Use cargo-deny advisories and pnpm audit.
- **GitHub secret scanning / push protection:** Secret Protection is paid. Gitleaks replaces it.
- **OpenSSF Scorecard action:** private repos need GHAS; low value solo.
- **Snyk, Sonar, Codecov, Socket, hosted Renovate:** send code or metadata to third parties. No clear need for private, data-sensitive code.
- **rustsec/audit-check:** last release 2024-09 (stale); cargo-deny already reads RustSec.
- **cargo-vet / cargo-crev:** per-crate audit upkeep is too heavy for a solo founder. Cargo-deny sources + Dependabot + committed `Cargo.lock` is enough.
- **harden-runner:** useful mainly with its SaaS dashboard (egress telemetry to a third party). Skip.
- **Miri:** the only `unsafe` is `Mmap::map` at `crates/heap-core/src/lib.rs:175`. Miri cannot run real mmap syscalls, so little value. Mitigate via fuzzing.
- **Semgrep OSS:** runs locally, but rule licensing and thin Rust/TS coverage are unverified; revisit later.
- **CODEOWNERS, size labels:** no value for a single owner.

## 4. Proposed workflow layout
Split `ci.yml`. All jobs: `permissions: contents: read`, concurrency with cancel-in-progress, SHA-pinned actions.

| Job | Runner | When | Required |
|---|---|---|---|
| `rust-lint` (fmt, clippy) | ubuntu | every PR | yes |
| `rust-test` (tests incl. doctests, `--all-targets`) | ubuntu | every PR | yes |
| `deny` (licenses, bans, sources, advisories) | ubuntu | every PR + weekly cron | yes |
| `ui` (frozen install, build, vitest, licences, eslint, audit) | ubuntu | every PR | yes |
| `e2e` (Playwright + axe) | ubuntu | PRs touching `apps/desktop/**` | yes |
| `hygiene` (blocked paths, big files, gitleaks) | ubuntu | every PR | yes |
| `workflows` (zizmor, actionlint) | ubuntu | PRs touching `.github/**` | yes |
| `windows-build` (release heapai, tauri no-bundle) | windows | Rust/Tauri paths + main | optional |
| `fuzz` | ubuntu nightly | 60 s on parser PRs; nightly cron | no |

Estimated PR cost: about 15-20 Linux minutes (roughly $0.10) plus about 10 Windows minutes (about $0.10) on relevant PRs, well inside the free credit with caching.

Branch protection: the plans page lists "Protected branches" under Pro for private repos, and rulesets are described for Team/Enterprise. On the Free plan required checks likely cannot be enforced; options are Pro, or treat checks as advisory. Path-filtered required checks need an always-run wrapper job so they do not block merges.

## 5. Sources
- https://docs.github.com/en/code-security/getting-started/github-security-features
- https://docs.github.com/en/billing/concepts/product-billing/github-actions
- https://docs.github.com/en/code-security/code-scanning/introduction-to-code-scanning/about-code-scanning
- https://codeql.github.com/docs/codeql-overview/supported-languages-and-frameworks/
- https://docs.github.com/en/get-started/learning-about-github/githubs-plans
- https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-protected-branches/about-protected-branches
- https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-rulesets/about-rulesets
- https://github.com/gitleaks/gitleaks-action
- https://github.com/zizmorcore/zizmor-action
- https://github.com/ossf/scorecard-action
- https://github.com/EmbarkStudios/cargo-deny-action/releases
- https://api.github.com/repos/{gitleaks/gitleaks-action, EmbarkStudios/cargo-deny-action, zizmorcore/zizmor-action, Swatinem/rust-cache, step-security/harden-runner, pnpm/action-setup, actions/checkout, rhysd/actionlint, google/osv-scanner-action, amannn/action-semantic-pull-request, rust-fuzz/cargo-fuzz, rustsec/audit-check, actions/dependency-review-action, crate-ci/typos}/releases/latest
