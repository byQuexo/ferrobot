"""Prints the notes of release `v<version>`: its one-line summary from the Roadmap's release
table, then its section of CHANGELOG.md. Run from the repository root:
python3 scripts/release-notes.py 0.1.14"""

import re
import sys

version = re.escape(sys.argv[1].removeprefix("v"))
log = open("CHANGELOG.md", encoding="utf-8").read()
section = re.search(rf"(?ms)^## \[{version}\][^\n]*\n(.*?)(?=^## \[|\Z)", log)
if not section:
    sys.exit(f"CHANGELOG.md has no section for {sys.argv[1]}")
roadmap = open("docs/wiki/Roadmap.md", encoding="utf-8").read()
row = re.search(rf"(?m)^\| v{version} \| [^|]* \| (.+?) \|\s*$", roadmap)
notes = "\n\n".join(([row.group(1)] if row else []) + [section.group(1).strip()])
# A bare @name notifies the GitHub user of that name.
print(re.sub(r"(?<![`\w])(@[A-Za-z][\w-]*)", r"`\1`", notes))
