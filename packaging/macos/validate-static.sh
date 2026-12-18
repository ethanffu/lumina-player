#!/usr/bin/env bash
# Static validation for the macOS packaging skeleton. Safe on Linux and macOS:
# performs no signing, notarization, DMG creation, network access or Rust builds.
#
# Checks shell syntax, plist parsing/keys (plutil + python3 plistlib), workflow
# action SHA pins and references, cask template rendering and dummy .app
# assembly. Used by .github/workflows/release-macos.yml and locally.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"

say() {
    echo "==> $*"
}

say "bash -n: packaging/macos shell scripts"
while IFS= read -r -d '' script; do
    bash -n "$script"
    echo "  ok: ${script#"$ROOT"/}"
done < <(find "$SCRIPT_DIR" -type f -name '*.sh' -print0)

say "plutil -lint (when available)"
if command -v plutil >/dev/null 2>&1; then
    while IFS= read -r -d '' plist; do
        plutil -lint "$plist" >/dev/null
        echo "  ok: ${plist#"$ROOT"/}"
    done < <(find "$SCRIPT_DIR" -type f -name '*.plist' -print0)
else
    echo "  note: plutil not available; Python plistlib validation below still runs"
fi

say "Python plist, document-type, cask and workflow static checks"
python3 - "$ROOT" "$SCRIPT_DIR" <<'PY'
import plistlib
import re
import sys
from pathlib import Path

root = Path(sys.argv[1])
script_dir = Path(sys.argv[2])

for plist_path in sorted(script_dir.glob("*.plist")):
    with plist_path.open("rb") as handle:
        plistlib.load(handle)
    print(f"  ok plist parse: {plist_path.relative_to(root)}")

with (script_dir / "Info.plist").open("rb") as handle:
    info = plistlib.load(handle)
if not isinstance(info, dict):
    raise SystemExit("error: Info.plist root must be a dictionary")

macos_bundle_id = "io.github.ethanffu.luminaplayer"
legacy_mixed_bundle_id = "io.github.ethanffu.LuminaPlayer"

expected_values = {
    "CFBundleIdentifier": macos_bundle_id,
    "CFBundleExecutable": "lumina-player",
    "CFBundlePackageType": "APPL",
    "CFBundleIconFile": "LuminaPlayer",
    "CFBundleShortVersionString": "@@VERSION@@",
    "CFBundleVersion": "@@BUILD_NUMBER@@",
    "LSMinimumSystemVersion": "@@MIN_MACOS@@",
    "LSApplicationCategoryType": "public.app-category.video",
}
for key, expected in expected_values.items():
    actual = info.get(key)
    if actual != expected:
        raise SystemExit(f"error: Info.plist {key}={actual!r}, expected {expected!r}")
if info.get("NSHighResolutionCapable") is not True:
    raise SystemExit("error: Info.plist NSHighResolutionCapable must be true")

playlist_src = (root / "crates/lumina-core/src/playlist.rs").read_text(encoding="utf-8")


def extension_const(name):
    match = re.search(rf"pub const {name}: &\[&str\] = &\[(.*?)\];", playlist_src, re.S)
    if not match:
        raise SystemExit(f"error: could not parse {name} from crates/lumina-core/src/playlist.rs")
    return re.findall(r'"([^"]+)"', match.group(1))


expected_extensions = {
    "Video": extension_const("VIDEO_EXTENSIONS"),
    "Audio": extension_const("AUDIO_EXTENSIONS"),
    "Playlist": extension_const("PLAYLIST_EXTENSIONS"),
    "Subtitle": extension_const("SUBTITLE_EXTENSIONS"),
}
document_types = info.get("CFBundleDocumentTypes")
if not isinstance(document_types, list):
    raise SystemExit("error: Info.plist CFBundleDocumentTypes must be an array")
actual_extensions = {}
for document_type in document_types:
    if not isinstance(document_type, dict):
        raise SystemExit("error: Info.plist CFBundleDocumentTypes entries must be dictionaries")
    if document_type.get("CFBundleTypeRole") != "Viewer":
        raise SystemExit("error: document types must use CFBundleTypeRole=Viewer")
    actual_extensions[document_type.get("CFBundleTypeName")] = list(
        document_type.get("CFBundleTypeExtensions", [])
    )
if actual_extensions != expected_extensions:
    raise SystemExit(
        "error: Info.plist CFBundleDocumentTypes extensions do not match "
        f"crates/lumina-core/src/playlist.rs: {actual_extensions!r} != {expected_extensions!r}"
    )
print("  ok Info.plist keys and document type extensions match lumina-core/playlist.rs")

with (script_dir / "entitlements.plist").open("rb") as handle:
    entitlements = plistlib.load(handle)
if not isinstance(entitlements, dict):
    raise SystemExit("error: entitlements.plist root must be a dictionary")
if entitlements.get("com.apple.security.cs.disable-library-validation") is not True:
    raise SystemExit(
        "error: entitlements.plist must enable the documented "
        "com.apple.security.cs.disable-library-validation entitlement"
    )
if "com.apple.security.app-sandbox" in entitlements:
    raise SystemExit("error: App Sandbox is not enabled in the packaging skeleton")
if any(not isinstance(value, bool) for value in entitlements.values()):
    raise SystemExit("error: entitlements.plist values must be booleans")
print("  ok entitlements.plist parses with the documented boolean entitlement")

cask_template = (script_dir / "homebrew/lumina-player.rb.template").read_text(encoding="utf-8")
for token in ("@@VERSION@@", "@@DMG_URL@@", "@@SHA256@@"):
    if token not in cask_template:
        raise SystemExit(f"error: cask template is missing {token}")
if 'app "Lumina Player.app"' not in cask_template:
    raise SystemExit("error: cask template must install Lumina Player.app")
if info["CFBundleIdentifier"] != macos_bundle_id:
    raise SystemExit(
        f"error: Info.plist CFBundleIdentifier must be the resolved macOS id {macos_bundle_id!r}"
    )
for artifact in (
    "packaging/macos/Info.plist",
    "packaging/macos/homebrew/lumina-player.rb.template",
    "packaging/macos/build-app.sh",
):
    artifact_text = (root / artifact).read_text(encoding="utf-8")
    if legacy_mixed_bundle_id in artifact_text:
        raise SystemExit(
            f"error: {artifact} still references the old mixed-case macOS bundle id "
            f"{legacy_mixed_bundle_id}; use {macos_bundle_id}"
        )
for zap_path in (
    f"~/Library/Preferences/{macos_bundle_id}.plist",
    f"~/Library/Saved Application State/{macos_bundle_id}.savedState",
):
    if zap_path not in cask_template:
        raise SystemExit(f"error: cask template zap paths must include {zap_path}")
print("  ok cask template placeholders, app stanza and lowercase bundle identifier")

docs_path = root / "docs/MACOS.md"
packaging_readme_path = script_dir / "README.md"
for doc_path in (docs_path, packaging_readme_path):
    if not doc_path.is_file():
        raise SystemExit(f"error: missing documentation file: {doc_path.relative_to(root)}")
    doc_text = doc_path.read_text(encoding="utf-8")
    if macos_bundle_id not in doc_text:
        raise SystemExit(
            f"error: {doc_path.relative_to(root)} must record the resolved macOS bundle id "
            f"{macos_bundle_id}"
        )
docs_macos = docs_path.read_text(encoding="utf-8")
matrix_heading = "## P1 acceptance matrix (Item 116)"
runbook_heading = "## P1 manual verification runbook"
matrix_start = docs_macos.find(matrix_heading)
runbook_start = docs_macos.find(runbook_heading)
if matrix_start == -1 or runbook_start == -1 or runbook_start <= matrix_start:
    raise SystemExit(
        "error: docs/MACOS.md must contain the P1 acceptance matrix section followed by "
        "the P1 manual verification runbook"
    )
matrix_text = docs_macos[matrix_start:runbook_start]
runbook_text = docs_macos[runbook_start:]
for area_number in range(1, 7):
    area = f"P1-{area_number}"
    if f"| {area} |" not in matrix_text:
        raise SystemExit(f"error: docs/MACOS.md P1 acceptance matrix is missing row {area}")
    area_match = re.search(
        rf"^### {area} — .*?(?=^### P1-|^## |\Z)", runbook_text, re.M | re.S
    )
    if not area_match:
        raise SystemExit(f"error: docs/MACOS.md P1 manual runbook is missing section {area}")
    area_text = area_match.group(0)
    for required in ("Expected result", "Evidence"):
        if required not in area_text:
            raise SystemExit(
                f"error: docs/MACOS.md P1 runbook {area} must include {required!r} entries"
            )
if "Confirm whether to keep the mixed-case id" in docs_macos:
    raise SystemExit(
        "error: docs/MACOS.md still contains the superseded bundle-id open question"
    )

p2_matrix_heading = "## P2 acceptance matrix (Item 127)"
p2_runbook_heading = "## P2 manual verification runbook"
p2_matrix_start = docs_macos.find(p2_matrix_heading)
p2_runbook_start = docs_macos.find(p2_runbook_heading)
if p2_matrix_start == -1 or p2_runbook_start == -1 or p2_runbook_start <= p2_matrix_start:
    raise SystemExit(
        "error: docs/MACOS.md must contain the P2 acceptance matrix section followed by "
        "the P2 manual verification runbook"
    )
if p2_matrix_start <= runbook_start:
    raise SystemExit(
        "error: docs/MACOS.md P2 acceptance matrix/runbook must follow the P1 runbook"
    )
p2_matrix_text = docs_macos[p2_matrix_start:p2_runbook_start]
p2_runbook_tail = docs_macos[p2_runbook_start:]
p2_next_section = re.search(r"^## ", p2_runbook_tail[len(p2_runbook_heading) :], re.M)
p2_runbook_text = (
    p2_runbook_tail[: len(p2_runbook_heading) + p2_next_section.start()]
    if p2_next_section
    else p2_runbook_tail
)
if "UNVERIFIED" not in p2_matrix_text:
    raise SystemExit(
        "error: docs/MACOS.md P2 acceptance matrix must mark runtime status UNVERIFIED"
    )
if "UNVERIFIED" not in p2_runbook_text.splitlines()[0]:
    raise SystemExit(
        "error: docs/MACOS.md P2 manual runbook heading must state UNVERIFIED"
    )
for area_number in range(1, 7):
    area = f"P2-{area_number}"
    row_lines = [line for line in p2_matrix_text.splitlines() if line.startswith(f"| {area} |")]
    if len(row_lines) != 1:
        raise SystemExit(
            f"error: docs/MACOS.md P2 acceptance matrix must contain exactly one row {area}"
        )
    if "UNVERIFIED" not in row_lines[0]:
        raise SystemExit(
            f"error: docs/MACOS.md P2 acceptance matrix row {area} must mark runtime status "
            "UNVERIFIED"
        )
    area_match = re.search(
        rf"^### {area} — .*?(?=^### P2-|^### P2 |^## |\Z)", p2_runbook_text, re.M | re.S
    )
    if not area_match:
        raise SystemExit(f"error: docs/MACOS.md P2 manual runbook is missing section {area}")
    area_text = area_match.group(0)
    for required in ("Expected result", "Evidence"):
        if required not in area_text:
            raise SystemExit(
                f"error: docs/MACOS.md P2 runbook {area} must include {required!r} entries"
            )
if "P2 acceptance evidence log" not in p2_runbook_text:
    raise SystemExit(
        "error: docs/MACOS.md P2 manual runbook must include the P2 acceptance evidence log"
    )
if "P2 acceptance evidence log" in docs_macos[:p2_matrix_start]:
    raise SystemExit(
        "error: docs/MACOS.md P2 evidence log must appear inside the P2 runbook section"
    )
print(
    "  ok docs/MACOS.md and packaging/macos/README.md record bundle id and P1/P2 runbook coverage"
)

workflow_path = root / ".github/workflows/release-macos.yml"
if not workflow_path.is_file():
    raise SystemExit("error: missing .github/workflows/release-macos.yml")
workflow = workflow_path.read_text(encoding="utf-8")
actions = []
for line in workflow.splitlines():
    match = re.match(r"^\s*(?:-\s+)?uses:\s*([^#\s]+)", line)
    if match:
        actions.append(match.group(1))
if not actions:
    raise SystemExit("error: release-macos.yml has no uses entries")
for action in actions:
    if action.startswith("./"):
        continue
    if not re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+@[0-9a-f]{40}", action):
        raise SystemExit(f"error: action is not pinned to a full commit SHA: {action}")
if re.search(r"\$\{\{\s*secrets\.", workflow):
    raise SystemExit("error: unsigned skeleton workflow must not reference secrets")
for relative_path in (
    ".github/scripts/check-release-versions.sh",
    "packaging/macos/validate-static.sh",
    "packaging/macos/build-app.sh",
    "packaging/macos/build-dmg.sh",
):
    if relative_path in workflow and not (root / relative_path).exists():
        raise SystemExit(
            f"error: release-macos.yml references missing path: {relative_path}"
        )
print("  ok release-macos.yml action SHA pins, no secrets, local references resolve")

try:
    import yaml
except ImportError:
    print("  note: PyYAML not installed; YAML parse skipped (GitHub parses workflow)")
else:
    parsed = yaml.safe_load(workflow)
    if not isinstance(parsed, dict):
        raise SystemExit("error: release-macos.yml did not parse as a YAML mapping")
    print("  ok release-macos.yml YAML parse (PyYAML)")
PY

say "Script --help smoke checks"
for name in build-app.sh build-dmg.sh sign-and-notarize.sh render-homebrew-cask.sh; do
    "$SCRIPT_DIR/$name" --help >/dev/null
    echo "  ok: packaging/macos/$name --help"
done

WORK="$(mktemp -d "${TMPDIR:-/tmp}/lumina-macos-validate.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT

say "Dummy .app bundle assembly and rendered Info.plist check"
printf '#!/bin/sh\nexit 0\n' > "$WORK/lumina-player"
chmod 755 "$WORK/lumina-player"
printf 'dummy-icon\n' > "$WORK/LuminaPlayer.icns"
"$SCRIPT_DIR/build-app.sh" \
    --bin "$WORK/lumina-player" \
    --out "$WORK/dist" \
    --version 0.1.0 \
    --build-number 1 \
    --min-macos 13.0 \
    --icon "$WORK/LuminaPlayer.icns" >/dev/null
APP="$WORK/dist/Lumina Player.app"
test -x "$APP/Contents/MacOS/lumina-player"
test -f "$APP/Contents/Info.plist"
test -f "$APP/Contents/Resources/LICENSE"
test -f "$APP/Contents/Resources/NOTICE"
test -f "$APP/Contents/Resources/LuminaPlayer.icns"
python3 - "$APP/Contents/Info.plist" <<'PY'
import plistlib
import sys

with open(sys.argv[1], "rb") as handle:
    info = plistlib.load(handle)
checks = {
    "CFBundleShortVersionString": "0.1.0",
    "CFBundleVersion": "1",
    "LSMinimumSystemVersion": "13.0",
    "CFBundleExecutable": "lumina-player",
    "CFBundleIdentifier": "io.github.ethanffu.luminaplayer",
}
for key, expected in checks.items():
    actual = info.get(key)
    if actual != expected:
        raise SystemExit(f"error: rendered Info.plist {key}={actual!r}, expected {expected!r}")
PY
echo "  ok dummy bundle layout and rendered Info.plist values"

say "Cask rendering from template"
SAMPLE_SHA="0000000000000000000000000000000000000000000000000000000000000000"
"$SCRIPT_DIR/render-homebrew-cask.sh" --version 0.1.0 --sha256 "$SAMPLE_SHA" --out "$WORK/lumina-player.rb"
test -f "$WORK/lumina-player.rb"
grep -Fq 'version "0.1.0"' "$WORK/lumina-player.rb"
grep -Fq "sha256 \"$SAMPLE_SHA\"" "$WORK/lumina-player.rb"
grep -Fq 'url "https://github.com/ethanffu/lumina-player/releases/download/v0.1.0/Lumina_Player-0.1.0.dmg"' "$WORK/lumina-player.rb"
if grep -Fq '@@' "$WORK/lumina-player.rb"; then
    echo "error: rendered cask still contains placeholder tokens" >&2
    exit 1
fi

printf 'dummy dmg\n' > "$WORK/Lumina_Player-0.1.0.dmg"
"$SCRIPT_DIR/render-homebrew-cask.sh" --version 0.1.0 --dmg "$WORK/Lumina_Player-0.1.0.dmg" --out "$WORK/from-dmg.rb"
if command -v shasum >/dev/null 2>&1; then
    EXPECTED_DMG_SHA="$(shasum -a 256 "$WORK/Lumina_Player-0.1.0.dmg" | awk '{print $1}')"
else
    EXPECTED_DMG_SHA="$(sha256sum "$WORK/Lumina_Player-0.1.0.dmg" | awk '{print $1}')"
fi
grep -Fq "sha256 \"$EXPECTED_DMG_SHA\"" "$WORK/from-dmg.rb"
echo "  ok rendered cask contains expected version, URL and SHA-256"

echo "macOS packaging static validation passed"
