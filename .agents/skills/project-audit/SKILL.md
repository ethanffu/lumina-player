---
name: project-audit
description: Perform a requested repository-wide maintenance audit covering structure, dependencies, documentation, installation, testing, and CI costs.
---

# Audit a repository

Start from manifests, documented entry points, configuration roots and workflows. Trace a clean installation, normal use, upgrade, rollback, and removal. Compare each documented promise with its implementation and checks. Sample representative modules before generalizing. Verify supposedly unused files against generated paths, dynamic loading, packaging, and supported platforms.

Account for cross-platform CI workflows and runner-minute cost, multi-platform packaging/release ownership, shared-layer queue bottlenecks, and ownership boundaries (shared crates and manifests via Compass; CI workflows, quality gates, docs and `.agents/skills/**` via Beacon). Stay read-only unless implementation is authorized by Helm. Group findings by root cause. Attach evidence, affected users, severity, remediation effort, and a way to verify each fix. Separate demonstrated defects from optional simplifications. Prioritize data loss and broken workflows, then reproducibility, recurring cost and maintainability. Identify excluded areas and avoid estimates unsupported by observations.
