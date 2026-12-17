---
name: code-review
description: Review a patch, commit range, or pull request for actionable regressions and missing tests when a review is requested.
---

# Review a change

Establish the requested base and head. For a PR examine the merge-base diff and separate local edits. Follow changed contracts through callers, failure paths, configuration, persistence, and tests. Check whether unusual inputs, retries, permissions or concurrent calls violate an invariant. Compare behavior before and after the change.

Stay read-only. Use existing evidence or safe isolated reproductions. For each finding cite the smallest relevant changed location, trigger, observed or predicted consequence, severity, and a practical correction or test. Flag uncertainty explicitly. Exclude unrelated debt and style preferences. If no actionable regression is supported, say so and identify remaining coverage gaps.
