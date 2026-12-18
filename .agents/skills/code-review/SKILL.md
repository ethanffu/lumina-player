---
name: code-review
description: Review a patch, commit range, or pull request for actionable regressions and missing tests when a review is requested.
---

# Review a change

Establish the requested base and head. For a PR examine the merge-base diff and separate local edits. Follow changed contracts through callers, failure paths, configuration, persistence, and tests. Check whether unusual inputs, retries, permissions or concurrent calls violate an invariant. Compare behavior before and after the change.

Check that the diff respects the `docs/OWNERSHIP.md` ownership boundaries and flag any out-of-bound edits. Flag missing regression tests. Stay read-only. Use existing evidence or safe isolated reproductions. For each finding cite the smallest relevant changed location, trigger, observed or predicted consequence, severity, and a practical correction or test. Flag uncertainty explicitly. Separate confirmed defects from potential risks, and label platform evidence explicitly as verified locally, CI/static, or unverified. Exclude unrelated debt and style preferences. If no actionable regression is supported, say so and identify remaining coverage gaps. Report findings to Helm.
