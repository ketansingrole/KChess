# 0937. Dependabot's pull requests join the merge queue by themselves

Status: Accepted, 2026-12-15.

## Context
Only the owner's pull requests joined the merge queue by themselves (`.mergify.yml`'s
`auto_merge_conditions`, ADR 0401). A Dependabot pull request with green CI waited for a person to
post `@mergifyio queue` or tick Mergify's box, and an agent asked to see one through stopped there:
its own `@mergifyio queue` comment is disarmed before it is posted, so it cannot queue one.

## Decision
A pull request opened by `dependabot[bot]` joins the queue by itself once CI is green, as the
owner's do, unless its title names `gpui`: gpui-kit's pull request starts a move by hand, rebasing
the patch in `vendor/`, and is not merged as it is (`.github/dependabot.yml`). The `hold` label
still keeps any pull request out.

## Consequences
A dependency update merges once `ci-passed` is green on it and on main in the queue, with no
person reading it. The cooldown in `.github/dependabot.yml` is what delays a release that is later
found to be compromised. Label one `hold` to keep it out.

## Where
- `.mergify.yml`
