#!/usr/bin/env python3
"""Measure distributable bytes. Never delete or modify the measured files."""

import argparse
import json
import os
import stat
import sys
from pathlib import Path

MIB = 1024 * 1024


def plain_stat(path):
    info = path.lstat()
    if stat.S_ISLNK(info.st_mode) or (
        getattr(info, "st_file_attributes", 0)
        & getattr(stat, "FILE_ATTRIBUTE_REPARSE_POINT", 0)
    ):
        raise ValueError(f"{path}: link or reparse point; refusing to count another location")
    return info


def file_size(path):
    info = plain_stat(path)
    if not stat.S_ISREG(info.st_mode):
        raise ValueError(f"{path}: expected a regular file")
    return info.st_size


def directory_size(path):
    total = files = 0
    pending = [path]
    while pending:
        current = pending.pop()
        if not stat.S_ISDIR(plain_stat(current).st_mode):
            raise ValueError(f"{current}: expected a directory")
        with os.scandir(current) as entries:
            for entry in entries:
                child = Path(entry.path)
                info = plain_stat(child)
                if stat.S_ISDIR(info.st_mode):
                    pending.append(child)
                elif stat.S_ISREG(info.st_mode):
                    total += info.st_size
                    files += 1
                else:
                    raise ValueError(f"{child}: cannot count a non-regular file")
    return {"bytes": total, "files": files}


def run(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--max-binary-bytes", type=int)
    parser.add_argument("--installer", type=Path)
    parser.add_argument("--staged-dir", type=Path)
    parser.add_argument("--installed-dir", type=Path)
    parser.add_argument("--app-data-dir", type=Path)
    args = parser.parse_args(argv)
    if args.max_binary_bytes is not None and args.max_binary_bytes <= 0:
        parser.error("--max-binary-bytes must be positive")

    try:
        scopes = {"release_binary": {"bytes": file_size(args.binary), "files": 1}}
        if args.installer is not None:
            scopes["installer_download"] = {"bytes": file_size(args.installer), "files": 1}
        if args.staged_dir is not None:
            scopes["staged_application_payload"] = directory_size(args.staged_dir)
        if args.installed_dir is not None:
            scopes["installed_application"] = directory_size(args.installed_dir)
        if args.app_data_dir is not None:
            scopes["local_app_data"] = directory_size(args.app_data_dir)
    except (OSError, ValueError) as error:
        print(f"Footprint check failed: {error}", file=sys.stderr)
        return 2

    for scope in scopes.values():
        scope["mib"] = round(scope["bytes"] / MIB, 3)
    print(json.dumps(scopes, indent=2, sort_keys=True))
    summary = os.environ.get("GITHUB_STEP_SUMMARY")
    if summary:
        with open(summary, "a", encoding="utf-8") as file:
            print("### QuotaOps disk footprint (logical bytes)", file=file)
            for name, row in scopes.items():
                print(f"- {name}: {row['bytes']:,} bytes ({row['mib']} MiB)", file=file)
            if args.max_binary_bytes is not None:
                print(f"- Preview binary ceiling: {args.max_binary_bytes:,} bytes", file=file)
    if args.max_binary_bytes is not None and scopes["release_binary"]["bytes"] > args.max_binary_bytes:
        print("Release binary exceeds the preview budget.", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(run())
