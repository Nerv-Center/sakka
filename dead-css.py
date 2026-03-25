#!/usr/bin/env python3
"""Dead CSS scanner for Sakka's reader theme.

Extracts class selectors from CSS files and checks whether each class
appears anywhere in HTML templates, JS files, or Rust source code that
generates HTML. Reports classes defined in CSS but never referenced.

Usage:
    python dead-css.py              # default scan
    python dead-css.py --verbose    # show where each class IS referenced
    python dead-css.py --json       # machine-readable output
"""

import argparse
import json
import re
import sys
from pathlib import Path

THEME_DIR = Path("engine/scaffold/themes/default")
CSS_FILES = [
    THEME_DIR / "static" / "style.css",
    THEME_DIR / "static" / "page-controls.css",
]

# Sources that can reference CSS classes
TEMPLATE_DIRS = [THEME_DIR, THEME_DIR / "partials"]
JS_DIR = THEME_DIR / "static"
RUST_SOURCES = [
    Path("engine/src/api/components.rs"),
    Path("engine/crates/sakka-content/src/compiler/typst_compiler.rs"),
]
# Typst helper files that generate HTML with class attributes
TYPST_SOURCES = [
    Path("engine/crates/sakka-content/src/compiler/sakka_helpers.typ"),
    Path("engine/crates/sakka-content/src/compiler/sakka_helpers_lsp.typ"),
]

# Classes created purely by JS at runtime — no HTML template reference expected.
# Keep this list small and justified; each entry should have a comment.
DYNAMIC_CLASSES = {
    # JS state toggles
    "nav-open",          # theme.js: hamburger menu toggle
    "open",              # reader.js: panel open state
    "active",            # reader.js, components.js: button/link active state
    "hidden",            # reader.js: toc hide toggle
    "revealed",          # components.js: spoiler reveal toggle
    "is-playing",        # components.js: audio player state
    # JS-created elements
    "sakka-bg-canvas",   # backgrounds.js: canvas element
    "carousel-clone",    # components.js: infinite scroll clones
    "carousel-dot",      # components.js: generated dots
    "carousel-dot-active",
    "carousel-hidden",   # components.js: hidden carousel
    "figure-lightbox",   # components.js: lightbox overlay
    "code-copy",         # components.js: copy button on code blocks
    "filter-hidden",     # components.js: filtered list items
    "filter-empty",      # components.js: "no results" message
    # JS dynamic class construction (prefix-based)
    "sakka-bar--strip",  # reader.js: strip mode
    "sakka-bar--reader", # reader.js: reader mode
    "sakka-bar-strip-active",  # reader.js: body class for strip
    "sakka-bar-backdrop",      # reader.js: backdrop element
}

# Prefixes where JS constructs class names dynamically (e.g. 'figure-' + value).
# Any CSS class starting with one of these prefixes is considered potentially
# referenced and will not be flagged.
# Utility classes — intentionally not referenced in existing templates.
# Available for new templates and theme creators. Excluded from dead scan.
UTILITY_CLASSES = {
    "text-fg", "text-muted", "text-accent", "bg-card", "bg-code",
    "text-xs", "text-sm", "text-base", "text-lg", "text-xl", "text-2xl",
    "font-bold", "font-semi", "text-center", "uppercase", "truncate",
    "no-underline", "leading-tight", "leading-relaxed",
    "flex", "flex-col", "flex-wrap", "flex-1", "inline-flex", "grid",
    "hidden", "items-center", "items-baseline", "items-start",
    "justify-center", "justify-between",
    "gap-xs", "gap-sm", "gap-md", "gap-lg", "gap-xl", "gap-2xl",
    "m-0", "mt-sm", "mt-md", "mt-lg", "mt-xl", "mt-2xl",
    "mb-sm", "mb-md", "mb-lg", "mb-xl", "mb-2xl",
    "p-sm", "p-md", "p-lg", "p-xl",
    "px-sm", "px-md", "px-lg", "py-sm", "py-md", "py-lg",
    "border", "border-t", "border-b",
    "rounded", "rounded-sm", "rounded-lg", "rounded-full",
    "shadow", "shadow-lg", "overflow-hidden", "sr-only",
    "w-full", "max-w-content",
}

DYNAMIC_PREFIXES = [
    "figure-",        # components.js: figure-left, figure-right, figure-wide, etc.
    "sakka-bg-",      # backgrounds.js: sakka-bg-{effect}
    "search-type--",  # search.js: search-type--post, search-type--wiki, etc.
    "hljs",           # highlight.js: syntax highlighting classes
    "carousel-fit-",  # sakka_helpers.typ: "carousel-fit-" + fit-class
    "sp-",            # sakka_helpers.typ: "sp-" + style (blur/mosaic/censored/block/redacted)
    "site-logo--",    # base.html: Tera interpolation site-logo--{{ logo_size }}
    "toc-h",          # post.html/wiki_page.html: Tera toc-h{{ entry.level }}
]


def extract_css_classes(css_path: Path) -> dict[str, str]:
    """Parse a CSS file and return {class_name: source_file} for every class selector."""
    classes = {}
    text = css_path.read_text(encoding="utf-8")

    # Strip comments
    text = re.sub(r"/\*.*?\*/", "", text, flags=re.DOTALL)

    # Match class selectors: .foo, .foo-bar, .foo--mod
    # Handles compound selectors (.a.b), combinators (.a > .b), pseudo (.a:hover)
    for m in re.finditer(r"\.([a-zA-Z_][a-zA-Z0-9_-]*)", text):
        cls = m.group(1)
        if cls not in classes:
            classes[cls] = css_path.name
    return classes


def scan_file_for_classes(path: Path, classes: set[str]) -> set[str]:
    """Return which of `classes` appear as substrings in the file."""
    try:
        text = path.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError):
        return set()

    found = set()
    for cls in classes:
        if cls in text:
            found.add(cls)
    return found


def scan_sources(classes: set[str]) -> dict[str, list[str]]:
    """Scan all source files and return {class_name: [files_where_found]}."""
    references: dict[str, list[str]] = {cls: [] for cls in classes}

    # HTML templates
    for d in TEMPLATE_DIRS:
        if not d.exists():
            continue
        for f in d.glob("*.html"):
            for cls in scan_file_for_classes(f, classes):
                references[cls].append(str(f.relative_to(".")))

    # JS files (non-minified only — minified libs like highlight.min.js
    # are covered by DYNAMIC_PREFIXES for hljs classes)
    if JS_DIR.exists():
        for f in JS_DIR.glob("*.js"):
            for cls in scan_file_for_classes(f, classes):
                references[cls].append(str(f.relative_to(".")))

    # Rust source (HTML generation)
    for f in RUST_SOURCES:
        if f.exists():
            for cls in scan_file_for_classes(f, classes):
                references[cls].append(str(f.relative_to(".")))

    # Typst helpers (emit HTML via html.elem with class attributes)
    for f in TYPST_SOURCES:
        if f.exists():
            for cls in scan_file_for_classes(f, classes):
                references[cls].append(str(f.relative_to(".")))

    return references


def is_dynamic(cls: str) -> bool:
    """Check if a class is known to be created dynamically (JS, Typst, or Tera)."""
    if cls in DYNAMIC_CLASSES:
        return True
    return any(cls.startswith(p) for p in DYNAMIC_PREFIXES)


def main():
    parser = argparse.ArgumentParser(description="Dead CSS scanner for Sakka themes")
    parser.add_argument("--verbose", "-v", action="store_true",
                        help="Show where each class is referenced")
    parser.add_argument("--json", action="store_true",
                        help="Output JSON instead of text")
    parser.add_argument("--include-dynamic", action="store_true",
                        help="Include JS-dynamic classes in dead list")
    args = parser.parse_args()

    # 1. Extract all CSS classes
    all_classes: dict[str, str] = {}
    for css in CSS_FILES:
        if not css.exists():
            print(f"Warning: {css} not found, skipping", file=sys.stderr)
            continue
        all_classes.update(extract_css_classes(css))

    if not all_classes:
        print("No CSS classes found.", file=sys.stderr)
        sys.exit(1)

    # 2. Scan sources for references
    references = scan_sources(set(all_classes.keys()))

    # 3. Classify
    dead = []
    dynamic_only = []
    utility_only = []
    used = []

    for cls in sorted(all_classes):
        refs = references[cls]
        if refs:
            used.append((cls, refs))
        elif cls in UTILITY_CLASSES:
            utility_only.append(cls)
        elif is_dynamic(cls):
            dynamic_only.append(cls)
        else:
            dead.append(cls)

    # 4. Output
    if args.json:
        result = {
            "total_classes": len(all_classes),
            "used": len(used),
            "utility": len(utility_only),
            "dynamic": len(dynamic_only),
            "dead": dead,
            "dead_count": len(dead),
        }
        if args.verbose:
            result["used_details"] = {cls: refs for cls, refs in used}
            result["dynamic_classes"] = dynamic_only
            result["utility_classes"] = utility_only
        print(json.dumps(result, indent=2))
    else:
        total = len(all_classes)
        print(f"CSS classes scanned: {total}")
        print(f"  Referenced in sources: {len(used)}")
        print(f"  Utility (available):  {len(utility_only)}")
        print(f"  JS-dynamic (skipped): {len(dynamic_only)}")
        print(f"  Dead (unreferenced):  {len(dead)}")
        print()

        if dead:
            print("Dead classes:")
            for cls in dead:
                src = all_classes[cls]
                print(f"  .{cls}  ({src})")
        else:
            print("No dead classes found.")

        if args.include_dynamic and dynamic_only:
            print(f"\nJS-dynamic classes ({len(dynamic_only)}):")
            for cls in sorted(dynamic_only):
                print(f"  .{cls}")

        if args.verbose and used:
            print(f"\nReferenced classes ({len(used)}):")
            for cls, refs in used:
                print(f"  .{cls}")
                for r in refs:
                    print(f"    <- {r}")

    sys.exit(1 if dead else 0)


if __name__ == "__main__":
    main()
