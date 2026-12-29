#!/usr/bin/env python3
"""Zero-dependency validator for ButterRunner engine recipes (`recipes/*.json`)."""

import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
RECIPES_DIR = ROOT / "recipes"

REQUIRED_TOP = {"id", "name", "priority", "detect", "exe_hints", "default_runner", "proton_preset"}
ALLOWED_TOP = REQUIRED_TOP | {"native_runner", "mtool_incompatible_native", "save_hints"}
ALLOWED_DETECT = {"any_files", "all_files", "any_globs", "dir_names", "exe_contains", "pe_imports"}
ALLOWED_EXE_HINTS = {"prefer_exact", "prefer_globs", "ignore_globs", "penalize_keywords"}
ALLOWED_PRESET = {"recommended_locale", "env", "optional_winetricks", "tips"}
ALLOWED_RUNNERS = {"proton"}


def check_str_list(obj, key, path, errors):
    val = obj.get(key)
    if val is None:
        return
    if not isinstance(val, list) or not all(isinstance(x, str) for x in val):
        errors.append(f"{path}: '{key}' must be a list of strings")


def main() -> int:
    if not RECIPES_DIR.is_dir():
        print(f"ERROR: recipes directory not found: {RECIPES_DIR}", file=sys.stderr)
        return 1

    files = sorted(p for p in RECIPES_DIR.glob("*.json") if p.name != "schema.json")
    if not files:
        print("ERROR: no recipe JSON files found", file=sys.stderr)
        return 1

    errors: list[str] = []
    seen_ids: dict[str, Path] = {}

    for path in files:
        rel = path.relative_to(ROOT)
        try:
            data = json.loads(path.read_text(encoding="utf-8"))
        except Exception as exc:
            errors.append(f"{rel}: invalid JSON: {exc}")
            continue

        if not isinstance(data, dict):
            errors.append(f"{rel}: root must be an object")
            continue

        missing = REQUIRED_TOP - set(data.keys())
        if missing:
            errors.append(f"{rel}: missing required fields: {sorted(missing)}")

        extra = set(data.keys()) - ALLOWED_TOP
        if extra:
            errors.append(f"{rel}: unexpected top-level fields: {sorted(extra)}")

        rid = data.get("id")
        if not isinstance(rid, str) or not rid.strip():
            errors.append(f"{rel}: 'id' must be a non-empty string")
        elif rid in seen_ids:
            errors.append(f"{rel}: duplicate recipe id '{rid}' (already in {seen_ids[rid]})")
        else:
            seen_ids[rid] = rel

        name = data.get("name")
        if not isinstance(name, str) or not name.strip():
            errors.append(f"{rel}: 'name' must be a non-empty string")

        prio = data.get("priority")
        if not isinstance(prio, int) or isinstance(prio, bool) or prio < 0:
            errors.append(f"{rel}: 'priority' must be a non-negative integer")

        if data.get("default_runner") not in ALLOWED_RUNNERS:
            errors.append(f"{rel}: 'default_runner' must be one of {sorted(ALLOWED_RUNNERS)}")

        native = data.get("native_runner")
        if native is not None and not isinstance(native, str):
            errors.append(f"{rel}: 'native_runner' must be string or null")

        if "mtool_incompatible_native" in data and not isinstance(data["mtool_incompatible_native"], bool):
            errors.append(f"{rel}: 'mtool_incompatible_native' must be boolean")

        detect = data.get("detect")
        if isinstance(detect, dict):
            extra_d = set(detect.keys()) - ALLOWED_DETECT
            if extra_d:
                errors.append(f"{rel}: unexpected detect keys: {sorted(extra_d)}")
            for k in ALLOWED_DETECT:
                check_str_list(detect, k, rel, errors)
        else:
            errors.append(f"{rel}: 'detect' must be an object")

        hints = data.get("exe_hints")
        if isinstance(hints, dict):
            extra_h = set(hints.keys()) - ALLOWED_EXE_HINTS
            if extra_h:
                errors.append(f"{rel}: unexpected exe_hints keys: {sorted(extra_h)}")
            for k in ALLOWED_EXE_HINTS:
                check_str_list(hints, k, rel, errors)
        else:
            errors.append(f"{rel}: 'exe_hints' must be an object")

        preset = data.get("proton_preset")
        if isinstance(preset, dict):
            extra_p = set(preset.keys()) - ALLOWED_PRESET
            if extra_p:
                errors.append(f"{rel}: unexpected proton_preset keys: {sorted(extra_p)}")
            if not isinstance(preset.get("recommended_locale"), str):
                errors.append(f"{rel}: proton_preset.recommended_locale must be a string")
            env = preset.get("env")
            if not isinstance(env, dict) or not all(
                isinstance(k, str) and isinstance(v, str) for k, v in env.items()
            ):
                errors.append(f"{rel}: proton_preset.env must be a string->string object")
            check_str_list(preset, "optional_winetricks", rel, errors)
            tips = preset.get("tips")
            if tips is not None and not isinstance(tips, str):
                errors.append(f"{rel}: proton_preset.tips must be a string")
            elif isinstance(tips, str) and ("http://" in tips or "https://" in tips):
                errors.append(f"{rel}: avoid embedding external download links in proton_preset.tips")
        else:
            errors.append(f"{rel}: 'proton_preset' must be an object")

        check_str_list(data, "save_hints", rel, errors)

    if errors:
        print("Recipe validation FAILED:", file=sys.stderr)
        for err in errors:
            print(f"  - {err}", file=sys.stderr)
        return 1

    print(f"Recipe validation OK: {len(files)} recipes verified.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
