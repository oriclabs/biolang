"""The example files the documentation reads, and the code that fetches them.

The guides on biolang.dev read files such as data/sequences.fasta. The site
serves the same files at https://biolang.dev/books/data/<name>, so the Python
and R code shown beside a BioLang example starts by downloading any it needs
that are not already there. Then it runs as pasted, from a terminal.

The correctness runners put this same code at the top of the scripts they run,
in an empty folder, so the download is exercised along with everything else
rather than shown untested.
"""
from __future__ import annotations

import re

BASE = "https://biolang.dev/books/data/"

# A file named under data/ in a code sample: data/sequences.fasta.
_FILE = re.compile(r"""["']data/([A-Za-z0-9_.-]+)["']""")


def files_in(*codes: str) -> list[str]:
    """The data/ files the code reads, in the order first named."""
    names: list[str] = []
    for code in codes:
        for name in _FILE.findall(code or ""):
            if name not in names:
                names.append(name)
    return names


def python_fetch(names: list[str]) -> str:
    """Python that downloads the named files into data/, unless present.

    The site turns away Python's default User-Agent, so the request names one.
    """
    if not names:
        return ""
    listed = ", ".join(f'"{name}"' for name in names)
    return "\n".join([
        "# The example files, from biolang.dev, unless they are already here.",
        "import os, urllib.request",
        'os.makedirs("data", exist_ok=True)',
        f"for name in [{listed}]:",
        '    if not os.path.exists(f"data/{name}"):',
        f'        request = urllib.request.Request(f"{BASE}{{name}}", headers={{"User-Agent": "biolang-docs"}})',
        '        with urllib.request.urlopen(request) as response, open(f"data/{name}", "wb") as out:',
        "            out.write(response.read())",
    ])


def r_fetch(names: list[str]) -> str:
    """R that downloads the named files into data/, unless present."""
    if not names:
        return ""
    listed = ", ".join(f'"{name}"' for name in names)
    return "\n".join([
        "# The example files, from biolang.dev, unless they are already here.",
        'dir.create("data", showWarnings = FALSE)',
        f"for (name in c({listed})) {{",
        '  if (!file.exists(file.path("data", name))) {',
        f'    download.file(paste0("{BASE}", name), file.path("data", name), mode = "wb", quiet = TRUE)',
        "  }",
        "}",
    ])
