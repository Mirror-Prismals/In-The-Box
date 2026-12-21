"""Generate a downstream release checkout pinned to a published In The Box commit."""
import argparse
from pathlib import Path
import subprocess
from build_individual import PRODUCTS, ROOT

LEADER = "https://github.com/Mirror-Prismals/In-The-Box.git"
REPOSITORIES = {
    "hyacinth": "Original-Hyacinth",
    "color": "Color-Distortion-Original",
    "summer": "Real-Summer",
    "starried": "Starried",
}


def generate(product, dest, revision):
    def git(*args):
        return subprocess.check_output(["git", "-C", dest, *args], text=True).strip()

    if git("status", "--porcelain"):
        raise SystemExit("Start with a clean downstream repository")
    if git("ls-files", "--", "In-The-Box") and (dest / "In-The-Box/.git").exists():
        raise SystemExit("Use a clean checkout without initialized submodules")
    commit = subprocess.check_output(["git", "-C", ROOT, "rev-parse", "--verify",
                                      revision + "^{commit}"], text=True).strip()
    name = PRODUCTS[product][0]
    repo = REPOSITORIES[product]
    (dest / ".gitmodules").write_text(
        '[submodule "In-The-Box"]\n\tpath = In-The-Box\n\turl = ' + LEADER + '\n')
    (dest / ".gitignore").write_text("/dist/\n.DS_Store\n")
    (dest / "Build.py").write_text(f'''"""Build {name} using the pinned rack sources."""
from pathlib import Path
import subprocess
import sys

root = Path(__file__).resolve().parent
leader = root / "In-The-Box"
expected = "{commit}"
if not (leader / "tools/build_individual.py").is_file():
    raise SystemExit("Clone with --recursive or run git submodule update --init")
if subprocess.check_output(["git", "-C", leader, "rev-parse", "HEAD"], text=True).strip() != expected:
    raise SystemExit("Run git submodule update --init to select the matching rack revision")
subprocess.run([sys.executable, leader / "tools/build_individual.py", "{product}",
                "--output", root / "dist"], check=True)
''')
    (dest / "README.md").write_text(f"""# {name}

[Download the plug-in for Mac](https://github.com/Mirror-Prismals/{repo}/releases/latest)

Install VST3, CLAP or both. Each plug-in contains its own editor and audio engine.
You do not need to install the rack. Quit your DAW, copy the bundles to
`~/Library/Audio/Plug-Ins/VST3` or `~/Library/Audio/Plug-Ins/CLAP`, then reopen your DAW.

## Build from source

The implementation lives in [In The Box](https://github.com/Mirror-Prismals/In-The-Box/tree/{commit}).
This release pins the same editor and audio code as the rack. Submit changes upstream.
The source includes license terms and third-party notices in that checkout.
GitHub's automatic ZIP omits submodules. Use the complete source link in the release or clone recursively.

On macOS with Python 3.11+, Xcode command line tools and a recent Rust toolchain, run

```sh
git clone --recursive https://github.com/Mirror-Prismals/{repo}.git
cd {repo}
rustup target add aarch64-apple-darwin x86_64-apple-darwin
python3 Build.py
```

Find the universal plug-in bundles under `dist/`.
""")
    git("add", "--", "Build.py", ".gitmodules", ".gitignore", "README.md")
    git("update-index", "--add", "--cacheinfo", f"160000,{commit},In-The-Box")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("product", choices=PRODUCTS)
    parser.add_argument("dest", type=Path)
    parser.add_argument("revision", help="published tag or commit in In-The-Box")
    args = parser.parse_args()
    generate(args.product, args.dest.resolve(), args.revision)
